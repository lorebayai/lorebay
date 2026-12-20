use std::collections::{BTreeSet, HashMap, HashSet};

use chrono::{DateTime, FixedOffset};
use sea_orm::sea_query::{
    CaseStatement, Expr, ExprTrait, JoinType, LockBehavior, LockType, Order, SimpleExpr,
};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, ConnectionTrait, DbBackend, DbErr, EntityName,
    EntityTrait, QueryFilter, QueryOrder, QuerySelect, QueryTrait, RelationTrait, Select,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::domain::id::decode_task_id;
use crate::domain::key::{ItemRef, KeyKind};
use crate::domain::stored::{stored_id, stored_time};
use crate::entity::space_agent_file::{ActiveModel, Column, Entity, Model, Relation};
use crate::entity::{space, space_task};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentFileRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> AgentFileRepository<'_, C> {
    pub async fn count_by_spaces(&self, spaces: &[Uuid]) -> Result<HashMap<Uuid, u64>, DbErr> {
        super::count_by_space(
            self.connection,
            Entity::find()
                .filter(Column::CompletedAt.is_not_null())
                .filter(Column::RefusedAt.is_null()),
            Column::SpaceId,
            Column::Id,
            spaces,
        )
        .await
    }

    fn space_files(
        &self,
        space: &str,
        filters: &crate::SpaceFileFilters,
    ) -> sea_orm::Select<Entity> {
        let mut query = Entity::find()
            .join(JoinType::InnerJoin, Relation::SpaceTask.def())
            .filter(Column::SpaceId.eq(stored_id(space)))
            .filter(Column::CompletedAt.is_not_null())
            .filter(Column::RefusedAt.is_null());
        if let Some(task) = &filters.task {
            query = query.filter(match ItemRef::parse(KeyKind::Task, task) {
                ItemRef::Key(number) => space_task::Column::Number.eq(number),
                ItemRef::Id(id) => space_task::Column::RandomId.eq(decode_task_id(id)),
            });
        }
        if let Some(name) = &filters.name {
            let (task, name) = name.split_once('/').unwrap_or(("", ""));
            let number = match ItemRef::parse(KeyKind::Task, task) {
                ItemRef::Key(number) => Some(number),
                _ => None,
            };
            query = query.filter(space_task::Column::Number.eq(number)).filter(
                Condition::any().add(Column::FileName.eq(name)).add(
                    Condition::all().add(Column::LinkAddress.is_not_null()).add(
                        Condition::any().add(Column::LinkTitle.eq(name)).add(
                            Condition::all()
                                .add(Column::LinkTitle.is_null())
                                .add(Column::LinkAddress.eq(name)),
                        ),
                    ),
                ),
            );
        }
        query
    }

    pub async fn space_file_tasks(
        &self,
        request: SpaceFileListRequest<'_>,
    ) -> Result<Vec<(Uuid, DateTime<FixedOffset>)>, DbErr> {
        let mut query = self
            .space_files(request.space, request.filters)
            .select_only()
            .column(Column::TaskId)
            .column_as(Column::CompletedAt.max(), "latest")
            .group_by(Column::TaskId);
        if let Some(after) = request.after {
            let time = stored_time(after.completed_at)?;
            query = query.having(
                Condition::any()
                    .add(Column::CompletedAt.max().lt(time))
                    .add(
                        Condition::all()
                            .add(Column::CompletedAt.max().eq(time))
                            .add(Column::TaskId.lt(after.task)),
                    ),
            );
        }
        query
            .order_by_desc(Column::CompletedAt.max())
            .order_by_desc(Column::TaskId)
            .limit(request.limit)
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub async fn files_in_tasks(
        &self,
        space: &str,
        filters: &crate::SpaceFileFilters,
        tasks: &[Uuid],
    ) -> Result<Vec<Model>, DbErr> {
        self.space_files(space, filters)
            .filter(Column::TaskId.is_in(tasks.iter().copied()))
            .order_by_asc(Column::Number)
            .all(self.connection)
            .await
    }

    pub async fn expired_store(
        &self,
        before: DateTime<FixedOffset>,
        after: Option<Uuid>,
    ) -> Result<Option<(Uuid, Uuid)>, DbErr> {
        let mut query = Entity::find()
            .select_only()
            .column(Column::Id)
            .column(Column::TenantId)
            .filter(Column::TenantId.in_subquery(super::tenant::live_tenant_ids()))
            .filter(Column::CompletedAt.is_null())
            .filter(Column::RefusedAt.is_null())
            .filter(Column::ExpiresAt.lt(before));
        if let Some(after) = after {
            query = query.filter(Column::Id.gt(after));
        }
        query
            .order_by_asc(Column::Id)
            .into_tuple()
            .one(self.connection)
            .await
    }

    pub async fn try_lock_expired_store(
        &self,
        id: Uuid,
        before: DateTime<FixedOffset>,
    ) -> Result<Option<Model>, DbErr> {
        let query = Entity::find_by_id(id)
            .filter(Column::CompletedAt.is_null())
            .filter(Column::RefusedAt.is_null())
            .filter(Column::ExpiresAt.lt(before));
        let query = if self.connection.get_database_backend() == DbBackend::Postgres {
            query.lock_with_behavior(LockType::Update, LockBehavior::SkipLocked)
        } else {
            query
        };
        query.one(self.connection).await
    }

    pub async fn tenant_files(
        &self,
        tenant: Uuid,
        from: Option<&str>,
        to: Option<&str>,
        limit: u64,
    ) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .join(JoinType::InnerJoin, Relation::Space.def())
            .filter(space::Column::TenantId.eq(tenant))
            .apply_if(from, |query, key| {
                query.filter(Column::Id.gt(stored_id(key)))
            })
            .apply_if(to, |query, key| {
                query.filter(Column::Id.lte(stored_id(key)))
            })
            .order_by_asc(Column::Id)
            .limit(limit)
            .all(self.connection)
            .await
    }

    pub async fn delete_ids(&self, ids: Vec<Uuid>) -> Result<(), DbErr> {
        Entity::delete_many()
            .filter(Column::Id.is_in(ids))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn referenced_locations(&self, locations: Vec<String>) -> Result<Vec<String>, DbErr> {
        if locations.is_empty() {
            return Ok(Vec::new());
        }
        let rows: Vec<(Option<String>, Option<String>)> = Entity::find()
            .select_only()
            .column(Column::StorageKey)
            .column(Column::TextStorageKey)
            .filter(
                Condition::any()
                    .add(Column::StorageKey.is_in(locations.iter().cloned()))
                    .add(Column::TextStorageKey.is_in(locations.iter().cloned())),
            )
            .filter(Column::RefusedAt.is_null())
            .into_tuple()
            .all(self.connection)
            .await?;
        let wanted: HashSet<&str> = locations.iter().map(String::as_str).collect();
        let mut matched = Vec::with_capacity(rows.len());
        for (storage_key, text_storage_key) in rows {
            if let Some(storage_key) = storage_key
                && wanted.contains(storage_key.as_str())
            {
                matched.push(storage_key);
            }
            if let Some(text_key) = text_storage_key
                && wanted.contains(text_key.as_str())
            {
                matched.push(text_key);
            }
        }
        Ok(matched)
    }

    pub async fn completed_page_for_task(
        &self,
        space: &str,
        task_id: Uuid,
        after: Option<TaskFileAfter>,
        limit: u64,
    ) -> Result<Vec<Model>, DbErr> {
        let Some(space_id) = stored_id(space) else {
            return Ok(Vec::new());
        };
        let rank_expr = task_file_rank_expr();
        let mut query = completed_for_task_query(space_id, task_id);
        if let Some(after) = after {
            query = query.filter(
                Condition::any().add(rank_expr.clone().gt(after.rank)).add(
                    Condition::all()
                        .add(rank_expr.clone().eq(after.rank))
                        .add(Column::Number.gt(after.number)),
                ),
            );
        }
        QueryOrder::order_by(query, rank_expr, Order::Asc)
            .order_by_asc(Column::Number)
            .limit(limit)
            .all(self.connection)
            .await
    }

    pub async fn completed_for_task(
        &self,
        space_id: Uuid,
        task_id: Uuid,
    ) -> Result<Vec<Model>, DbErr> {
        self.completed_for_task_with_lock(space_id, task_id, None)
            .await
    }

    pub async fn completed_for_tasks(
        &self,
        space_id: Uuid,
        task_ids: BTreeSet<Uuid>,
    ) -> Result<Vec<Model>, DbErr> {
        if task_ids.is_empty() {
            return Ok(Vec::new());
        }
        QueryOrder::order_by(
            completed_files_query(space_id).filter(Column::TaskId.is_in(task_ids)),
            task_file_rank_expr(),
            Order::Asc,
        )
        .order_by_asc(Column::Number)
        .all(self.connection)
        .await
    }

    pub async fn completed_for_task_shared(
        &self,
        space_id: Uuid,
        task_id: Uuid,
    ) -> Result<Vec<Model>, DbErr> {
        self.completed_for_task_with_lock(space_id, task_id, Some(LockType::Share))
            .await
    }

    async fn completed_for_task_with_lock(
        &self,
        space_id: Uuid,
        task_id: Uuid,
        lock: Option<LockType>,
    ) -> Result<Vec<Model>, DbErr> {
        let mut query = QueryOrder::order_by(
            completed_for_task_query(space_id, task_id),
            task_file_rank_expr(),
            Order::Asc,
        )
        .order_by_asc(Column::Number);
        if let Some(lock) = lock
            && self.connection.get_database_backend() == DbBackend::Postgres
        {
            query = query.lock(lock);
        }
        query.all(self.connection).await
    }

    pub async fn by_ids(&self, ids: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        let mut rows = Vec::new();
        for chunk in ids.chunks(super::RESULT_BATCH) {
            rows.extend(
                Entity::find()
                    .filter(Column::Id.is_in(chunk.iter().copied()))
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(rows)
    }

    pub async fn completed_for_task_item(
        &self,
        task_id: Uuid,
        item: ItemRef<'_>,
    ) -> Result<Option<Model>, DbErr> {
        let Some(condition) = item.condition(Column::Number, Column::Id) else {
            return Ok(None);
        };
        let mut query = Entity::find()
            .filter(Column::TaskId.eq(task_id))
            .filter(condition)
            .filter(Column::CompletedAt.is_not_null());
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock(LockType::Update);
        }
        query.one(self.connection).await
    }

    pub async fn lock_for_task(&self, task_id: Uuid) -> Result<(), DbErr> {
        if self.connection.get_database_backend() == DbBackend::Postgres {
            Entity::find()
                .filter(Column::TaskId.eq(task_id))
                .order_by_asc(Column::Id)
                .lock(LockType::Update)
                .all(self.connection)
                .await?;
        }
        Ok(())
    }

    pub async fn by_task_and_link_address(
        &self,
        task_id: Uuid,
        address: &str,
    ) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::TaskId.eq(task_id))
            .filter(Column::LinkAddress.eq(address))
            .one(self.connection)
            .await
    }

    pub async fn by_id(
        &self,
        tenant: &str,
        id: &str,
        lock: bool,
    ) -> Result<Option<(Model, space_task::Model)>, DbErr> {
        let (Some(tenant), Some(id)) = (stored_id(tenant), stored_id(id)) else {
            return Ok(None);
        };
        let mut query = Entity::find_by_id(id)
            .join(JoinType::InnerJoin, Relation::Space.def())
            .filter(space::Column::TenantId.eq(tenant))
            .find_both_related(space_task::Entity);
        if lock && self.connection.get_database_backend() == DbBackend::Postgres {
            QueryTrait::query(&mut query).lock_with_tables(LockType::Update, [Entity.table_ref()]);
        }
        query.one(self.connection).await
    }

    pub async fn completed_by_task_and_file_name(
        &self,
        task: Uuid,
        name: &str,
        after: i64,
    ) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::TaskId.eq(task))
            .filter(Column::FileName.eq(name))
            .filter(Column::LinkAddress.is_null())
            .filter(Column::CompletedAt.is_not_null())
            .filter(Column::RefusedAt.is_null())
            .filter(Column::Number.gt(after))
            .order_by_asc(Column::Number)
            .limit(50)
            .all(self.connection)
            .await
    }

    pub async fn completed_in_space(
        &self,
        space_id: &str,
        item: ItemRef<'_>,
    ) -> Result<Option<Model>, DbErr> {
        let Some(condition) = item.condition(Column::Number, Column::Id) else {
            return Ok(None);
        };
        Entity::find()
            .filter(Column::SpaceId.eq(stored_id(space_id)))
            .filter(condition)
            .filter(Column::RefusedAt.is_null())
            .filter(Column::CompletedAt.is_not_null())
            .one(self.connection)
            .await
    }

    pub async fn completed(&self, task_id: &str) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::TaskId.eq(stored_id(task_id)))
            .filter(Column::CompletedAt.is_not_null())
            .order_by_asc(Column::Number)
            .all(self.connection)
            .await
    }

    pub async fn insert(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.insert(self.connection).await
    }

    pub async fn delete_task_agent_files(&self, task_id: &str) -> Result<Vec<Model>, DbErr> {
        self.delete_returning(Column::TaskId.eq(stored_id(task_id)))
            .await
    }

    pub async fn delete(&self, id: Uuid) -> Result<(), DbErr> {
        Entity::delete_by_id(id).exec(self.connection).await?;
        Ok(())
    }

    pub async fn update(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.update(self.connection).await
    }

    /// The space of a file in the given tenant; `None` for a malformed ID or a file in another tenant.
    pub async fn space_of(&self, tenant: &str, id: &str) -> Result<Option<Uuid>, DbErr> {
        let (Some(tenant), Some(id)) = (stored_id(tenant), stored_id(id)) else {
            return Ok(None);
        };
        Entity::find_by_id(id)
            .select_only()
            .column(Column::SpaceId)
            .join(JoinType::InnerJoin, Relation::Space.def())
            .filter(space::Column::TenantId.eq(tenant))
            .into_tuple::<Uuid>()
            .one(self.connection)
            .await
    }

    async fn delete_returning(&self, condition: Expr) -> Result<Vec<Model>, DbErr> {
        let mut rows = Entity::delete_many()
            .filter(condition)
            .exec_with_returning(self.connection)
            .await?;
        rows.sort_by_key(|row| row.id);
        Ok(rows)
    }
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SpaceFileAfter {
    pub task: Uuid,
    pub completed_at: i64,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SpaceFileListRequest<'a> {
    pub space: &'a str,
    pub filters: &'a crate::SpaceFileFilters,
    pub after: Option<SpaceFileAfter>,
    pub limit: u64,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskFileAfter {
    pub rank: i32,
    pub number: i64,
}

fn completed_for_task_query(space_id: Uuid, task_id: Uuid) -> Select<Entity> {
    completed_files_query(space_id).filter(Column::TaskId.eq(task_id))
}

fn completed_files_query(space_id: Uuid) -> Select<Entity> {
    Entity::find()
        .filter(Column::SpaceId.eq(space_id))
        .filter(Column::CompletedAt.is_not_null())
        .filter(Column::RefusedAt.is_null())
}

fn task_file_rank_expr() -> SimpleExpr {
    CaseStatement::new()
        .case(
            Expr::col(Column::LinkAddress)
                .is_null()
                .and(Expr::col(Column::Role).eq("requested")),
            0,
        )
        .case(Expr::col(Column::LinkAddress).is_null(), 1)
        .finally(2)
        .into()
}
