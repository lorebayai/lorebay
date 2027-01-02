use std::collections::{BTreeSet, HashMap};

use chrono::{DateTime, FixedOffset};
use lorebay_storage::{Scope, ScopeKind, scope_has_tombstone};
use sea_orm::sea_query::{
    CaseStatement, Expr, ExprTrait, Func, LockType, Order, Query, SimpleExpr,
};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, ConnectionTrait, DbBackend, DbErr, EntityTrait,
    QueryFilter, QueryOrder, QuerySelect, QueryTrait, Select,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::{NameKind, SearchNameRepository};
use crate::domain::key::ItemRef;
use crate::domain::stored::{stored_id, stored_micros, stored_time};
use crate::entity::space_agent_file::{ActiveModel, Column, Entity, Model};
use crate::entity::{
    space_agent_file_version as version, space_knowledge as knowledge,
    space_knowledge_proposal as proposal, space_task,
};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentFileRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> AgentFileRepository<'_, C> {
    pub(crate) async fn live_knowledge_file_ids(
        &self,
        tenant: Uuid,
        entry: Uuid,
    ) -> Result<Vec<Uuid>, DbErr> {
        visible_files_query()
            .select_only()
            .column(Column::Id)
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::KnowledgeId.eq(entry))
            .order_by_asc(Column::Id)
            .into_tuple()
            .all(self.connection)
            .await
    }
    pub(crate) async fn knowledge_files(
        &self,
        tenant: Uuid,
        entry_ids: &[Uuid],
    ) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::KnowledgeId.is_in(entry_ids.iter().copied()))
            .order_by_asc(Column::Id)
            .all(self.connection)
            .await
    }

    pub(crate) async fn lock_knowledge_file_ids(
        &self,
        tenant: Uuid,
        entry: Uuid,
    ) -> Result<Vec<Uuid>, DbErr> {
        let mut query = Entity::find()
            .select_only()
            .column(Column::Id)
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::KnowledgeId.eq(entry))
            .order_by_asc(Column::Id);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock_exclusive();
        }
        query.into_tuple().all(self.connection).await
    }

    pub(crate) async fn attachment_readable(
        &self,
        file: &Model,
        reader: Option<(Uuid, crate::SpaceRole)>,
    ) -> Result<bool, DbErr> {
        let access = match reader {
            Some((person, role)) => {
                let leads = matches!(role, crate::SpaceRole::Admin | crate::SpaceRole::Owner)
                    .then_some(file.space_id)
                    .into_iter()
                    .collect::<Vec<_>>();
                let contributors = (role == crate::SpaceRole::Contributor)
                    .then_some(file.space_id)
                    .into_iter()
                    .collect::<Vec<_>>();
                readable_attachment_condition(person, (&leads, &contributors))
            }
            None => published_attachment_condition(),
        };
        Ok(Entity::find()
            .select_only()
            .column(Column::Id)
            .filter(Column::TenantId.eq(file.tenant_id))
            .filter(Column::Id.eq(file.id))
            .filter(access)
            .into_tuple::<Uuid>()
            .one(self.connection)
            .await?
            .is_some())
    }

    pub(crate) async fn search_candidates(
        &self,
        (tenant, space): (Uuid, Uuid),
        (task, files): (Option<Uuid>, Option<&[Uuid]>),
    ) -> Result<Vec<Model>, DbErr> {
        let mut query = visible_files_query()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::SpaceId.eq(space))
            .filter(Column::TaskId.is_not_null());
        if let Some(task) = task {
            query = query.filter(Column::TaskId.eq(task));
        }
        if let Some(files) = files {
            query = query.filter(Column::Id.is_in(files.iter().copied()));
        }
        query.all(self.connection).await
    }

    pub(crate) async fn search_files_named(
        &self,
        (tenant, space): (Uuid, Uuid),
        task: Uuid,
        name: &str,
    ) -> Result<Vec<Model>, DbErr> {
        visible_files_query()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::SpaceId.eq(space))
            .filter(Column::TaskId.eq(task))
            .filter(file_name_condition(name))
            .order_by_asc(Column::Id)
            .all(self.connection)
            .await
    }

    pub async fn count_by_spaces(&self, spaces: &[Uuid]) -> Result<HashMap<Uuid, u64>, DbErr> {
        super::count_by_space(
            self.connection,
            visible_files_query(),
            Column::SpaceId,
            Column::Id,
            spaces,
        )
        .await
    }

    fn resolved_space_files(
        &self,
        scope: (Uuid, Uuid),
        task: Option<Uuid>,
        files: Option<&[Uuid]>,
    ) -> sea_orm::Select<Entity> {
        self.listed_space_files(scope, task, files)
            .filter(Column::TaskId.is_not_null())
    }

    fn listed_space_files(
        &self,
        (tenant, space): (Uuid, Uuid),
        task: Option<Uuid>,
        files: Option<&[Uuid]>,
    ) -> sea_orm::Select<Entity> {
        let mut query = visible_files_query()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::SpaceId.eq(space));
        if let Some(task) = task {
            query = query.filter(Column::TaskId.eq(task));
        }
        if let Some(files) = files {
            query = query.filter(Column::Id.is_in(files.iter().copied()));
        }
        query
    }

    pub async fn space_file_tasks(
        &self,
        request: SpaceFileListRequest<'_>,
    ) -> Result<Vec<(Uuid, DateTime<FixedOffset>)>, DbErr> {
        let query =
            self.resolved_space_files((request.tenant, request.space), request.task, request.files);
        self.newest_groups(query, request).await
    }

    /// Like `space_file_tasks`, with a group for each check and entry that holds attached files.
    pub async fn space_file_groups(
        &self,
        request: SpaceFileListRequest<'_>,
    ) -> Result<Vec<(Uuid, DateTime<FixedOffset>)>, DbErr> {
        let query =
            self.listed_space_files((request.tenant, request.space), request.task, request.files);
        self.newest_groups(query, request).await
    }

    async fn newest_groups(
        &self,
        query: sea_orm::Select<Entity>,
        request: SpaceFileListRequest<'_>,
    ) -> Result<Vec<(Uuid, DateTime<FixedOffset>)>, DbErr> {
        let mut query = query
            .select_only()
            .column_as(file_group(), "group_id")
            .column_as(Column::CompletedAt.max(), "latest")
            .group_by(file_group());
        if let Some(after) = request.after {
            let time = stored_time(after.completed_at)?;
            query = query.having(
                Condition::any()
                    .add(Column::CompletedAt.max().lt(time))
                    .add(
                        Condition::all()
                            .add(Column::CompletedAt.max().eq(time))
                            .add(file_group().lt(after.group)),
                    ),
            );
        }
        query
            .order_by_desc(Column::CompletedAt.max())
            .order_by_desc(file_group())
            .limit(request.limit)
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub async fn files_in_tasks(
        &self,
        (tenant, space): (Uuid, Uuid),
        files_filter: Option<&[Uuid]>,
        tasks: &[Uuid],
    ) -> Result<Vec<Model>, DbErr> {
        self.resolved_space_files((tenant, space), None, files_filter)
            .filter(Column::TaskId.is_in(tasks.iter().copied()))
            .order_by_asc(Column::Number)
            .all(self.connection)
            .await
    }

    pub async fn files_in_groups(
        &self,
        scope: (Uuid, Uuid),
        files_filter: Option<&[Uuid]>,
        groups: &[Uuid],
    ) -> Result<Vec<Model>, DbErr> {
        let of_group = [Column::TaskId, Column::CheckId, Column::KnowledgeId]
            .into_iter()
            .fold(Condition::any(), |any, column| {
                any.add(column.is_in(groups.iter().copied()))
            });
        self.listed_space_files(scope, None, files_filter)
            .filter(of_group)
            .order_by_asc(Column::Number)
            .all(self.connection)
            .await
    }

    pub async fn recent_space_files(
        &self,
        request: RankedFileListRequest<'_>,
    ) -> Result<Vec<Model>, DbErr> {
        let mut query =
            self.resolved_space_files((request.tenant, request.space), request.task, request.files);
        if let Some(extra) = request.extra {
            query = query.filter(extra);
        }
        if let Some((completed_at, file)) = request.after {
            let time = stored_micros(completed_at).ok_or_else(|| {
                DbErr::Type(format!("Invalid stored Unix microseconds: {completed_at}"))
            })?;
            query = query.filter(
                Condition::any().add(Column::CompletedAt.lt(time)).add(
                    Condition::all()
                        .add(Column::CompletedAt.eq(time))
                        .add(Column::Id.lt(file)),
                ),
            );
        }
        query
            .order_by_desc(Column::CompletedAt)
            .order_by_desc(Column::Id)
            .limit(request.limit)
            .all(self.connection)
            .await
    }

    pub async fn ranged_files(
        &self,
        scope: &Scope,
        from: Option<Uuid>,
        to: Option<Uuid>,
        limit: u64,
    ) -> Result<Vec<(Uuid, Uuid, Uuid)>, DbErr> {
        let mut query =
            Entity::find()
                .select_only()
                .columns([Column::Id, Column::TenantId, Column::SpaceId]);
        query = match scope.kind {
            ScopeKind::Tenant => query.filter(Column::TenantId.eq(scope.id)),
            ScopeKind::Space => query.filter(Column::SpaceId.eq(scope.id)),
            ScopeKind::Record => query.filter(
                Condition::any()
                    .add(Column::TaskId.eq(scope.id))
                    .add(Column::GoalId.eq(scope.id)),
            ),
            ScopeKind::File => query.filter(Column::Id.eq(scope.id)),
            _ => return Ok(Vec::new()),
        };
        query
            .apply_if(from, |query, id| query.filter(Column::Id.gt(id)))
            .apply_if(to, |query, id| query.filter(Column::Id.lte(id)))
            .order_by_asc(Column::Id)
            .limit(limit)
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub async fn delete_ids(&self, ids: Vec<Uuid>) -> Result<(), DbErr> {
        self.delete_returning(Column::Id.is_in(ids)).await?;
        Ok(())
    }

    pub(crate) async fn delete_ids_in_tenant(
        &self,
        tenant: Uuid,
        ids: Vec<Uuid>,
    ) -> Result<(), DbErr> {
        self.delete_returning(Column::TenantId.eq(tenant).and(Column::Id.is_in(ids)))
            .await?;
        Ok(())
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
        let mut query = visible_files_query()
            .filter(Column::SpaceId.eq(space_id))
            .filter(Column::TaskId.eq(task_id));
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

    pub async fn completed_for_tasks_across_spaces(
        &self,
        tenant_id: Uuid,
        spaces: &[Uuid],
        tasks: &[Uuid],
    ) -> Result<Vec<Model>, DbErr> {
        if spaces.is_empty() || tasks.is_empty() {
            return Ok(Vec::new());
        }
        let mut files = Entity::find()
            .filter(Column::TenantId.eq(tenant_id))
            .filter(Column::SpaceId.is_in(spaces.iter().copied()))
            .filter(Column::TaskId.is_in(tasks.iter().copied()))
            .filter(Column::Capture.eq(false))
            .filter(Column::CompletedAt.is_not_null())
            .all(self.connection)
            .await?;
        files.sort_by_key(|file| (task_file_rank(file), file.number));
        Ok(files)
    }

    pub async fn by_task_and_name(
        &self,
        task: Uuid,
        name: &str,
        lock: bool,
    ) -> Result<Option<Model>, DbErr> {
        let mut query = Entity::find()
            .filter(Column::TaskId.eq(task))
            .filter(Column::FileName.eq(name))
            .filter(Column::Capture.eq(false));
        if lock && self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock_exclusive();
        }
        query.one(self.connection).await
    }

    /// Non-capture completed stored files of `tasks` matching one of `file_ids` or `names`.
    pub async fn deliverable_candidates(
        &self,
        tenant: Uuid,
        tasks: &[Uuid],
        file_ids: &[Uuid],
        names: &[String],
    ) -> Result<Vec<Model>, DbErr> {
        if tasks.is_empty() || (file_ids.is_empty() && names.is_empty()) {
            return Ok(Vec::new());
        }
        let mut matcher = Condition::any();
        if !file_ids.is_empty() {
            matcher = matcher.add(Column::Id.is_in(super::unique_uuids(file_ids)));
        }
        if !names.is_empty() {
            let unique_names: BTreeSet<&str> = names.iter().map(String::as_str).collect();
            matcher = matcher.add(Column::FileName.is_in(unique_names));
        }
        let mut rows = Vec::new();
        for chunk in super::unique_uuids(tasks).chunks(super::RESULT_BATCH) {
            rows.extend(
                Entity::find()
                    .filter(Column::TenantId.eq(tenant))
                    .filter(Column::TaskId.is_in(chunk.iter().copied()))
                    .filter(Column::Capture.eq(false))
                    .filter(Column::LinkAddress.is_null())
                    .filter(Column::CompletedAt.is_not_null())
                    .filter(Column::FileName.is_not_null())
                    .filter(matcher.clone())
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(rows)
    }

    pub async fn by_check_and_name(
        &self,
        (tenant, check): (Uuid, Uuid),
        name: &str,
    ) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::CheckId.eq(check))
            .filter(Column::CheckName.eq(name))
            .one(self.connection)
            .await
    }

    pub async fn by_entry_and_name(
        &self,
        (tenant, entry): (Uuid, Uuid),
        name: &str,
    ) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::KnowledgeId.eq(entry))
            .filter(Column::KnowledgeReservedName.eq(name))
            .filter(Column::KnowledgeName.is_not_null())
            .one(self.connection)
            .await
    }

    pub async fn by_proposals_and_name(
        &self,
        (tenant, proposals): (Uuid, &[Uuid]),
        name: &str,
    ) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::ProposalId.is_in(proposals.iter().copied()))
            .filter(Column::ProposalName.eq(name))
            .all(self.connection)
            .await
    }

    pub async fn check_file_names(
        &self,
        (tenant, check_id): (Uuid, Uuid),
    ) -> Result<Vec<String>, DbErr> {
        Entity::find()
            .select_only()
            .column(Column::CheckName)
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::CheckId.eq(check_id))
            .filter(Column::CheckName.is_not_null())
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub async fn task_file_names(
        &self,
        (tenant, space, task): (Uuid, Uuid, Uuid),
    ) -> Result<Vec<String>, DbErr> {
        Entity::find()
            .select_only()
            .column(Column::FileName)
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::SpaceId.eq(space))
            .filter(Column::TaskId.eq(task))
            .filter(Column::Capture.eq(false))
            .filter(Column::FileName.is_not_null())
            .into_tuple()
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
        let mut query = completed_for_task_query(space_id, task_id).order_by_asc(Column::Id);
        if let Some(lock) = lock
            && self.connection.get_database_backend() == DbBackend::Postgres
        {
            query = query.lock(lock);
        }
        let mut files = query.all(self.connection).await?;
        files.sort_by_key(|file| (task_file_rank(file), file.number));
        Ok(files)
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

    pub async fn in_tenant(&self, tenant: Uuid, ids: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        self.in_tenant_with(tenant, ids, Condition::all()).await
    }

    pub(crate) async fn in_tenant_with(
        &self,
        tenant: Uuid,
        ids: &[Uuid],
        condition: Condition,
    ) -> Result<Vec<Model>, DbErr> {
        let unique = super::unique_uuids(ids);
        let mut rows = Vec::new();
        for chunk in unique.chunks(super::RESULT_BATCH) {
            rows.extend(
                Entity::find()
                    .filter(Column::TenantId.eq(tenant))
                    .filter(Column::Id.is_in(chunk.iter().copied()))
                    .filter(condition.clone())
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(rows)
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

    pub(crate) async fn find_by_capture_version(
        &self,
        tenant_id: Uuid,
        version_id: Uuid,
        excluding: Option<Uuid>,
    ) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::TenantId.eq(tenant_id))
            .filter(Column::LinkCaptureVersionId.eq(version_id))
            .apply_if(excluding, |query, id| query.filter(Column::Id.ne(id)))
            .one(self.connection)
            .await
    }

    pub async fn by_id(&self, id: Uuid) -> Result<Option<Model>, DbErr> {
        Entity::find_by_id(id).one(self.connection).await
    }

    pub(crate) async fn in_tenant_by_id(
        &self,
        (tenant, id): (Uuid, Uuid),
        lock: Option<LockType>,
    ) -> Result<Option<Model>, DbErr> {
        let mut query = Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::Id.eq(id));
        if let Some(lock) = lock
            && self.connection.get_database_backend() == DbBackend::Postgres
        {
            query = query.lock(lock);
        }
        query.one(self.connection).await
    }

    pub async fn by_link_token(&self, token: &str) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::LinkToken.eq(token))
            .one(self.connection)
            .await
    }

    pub async fn with_task(
        &self,
        tenant: &str,
        id: &str,
    ) -> Result<Option<(Model, space_task::Model)>, DbErr> {
        let (Some(tenant), Some(id)) = (stored_id(tenant), stored_id(id)) else {
            return Ok(None);
        };
        Entity::find_by_id(id)
            .filter(Column::TenantId.eq(tenant))
            .find_both_related(space_task::Entity)
            .one(self.connection)
            .await
    }

    pub async fn lock_by_id(&self, id: Uuid) -> Result<Option<Model>, DbErr> {
        self.lock_by_ids_asc(&[id]).await.map(|mut rows| rows.pop())
    }

    pub async fn lock_by_ids_asc(&self, ids: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        let mut query = Entity::find()
            .filter(Column::Id.is_in(ids.iter().copied()))
            .order_by_asc(Column::Id);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock_exclusive();
        }
        query.all(self.connection).await
    }

    pub(crate) async fn lock_in_tenant(
        &self,
        tenant: Uuid,
        ids: &[Uuid],
        selection: Condition,
    ) -> Result<Vec<Model>, DbErr> {
        let mut rows = Vec::new();
        for ids in super::unique_uuids(ids).chunks(super::RESULT_BATCH) {
            let mut query = Entity::find()
                .filter(Column::TenantId.eq(tenant))
                .filter(Column::Id.is_in(ids.iter().copied()))
                .filter(selection.clone())
                .order_by_asc(Column::Id);
            if self.connection.get_database_backend() == DbBackend::Postgres {
                query = query.lock_exclusive();
            }
            rows.extend(query.all(self.connection).await?);
        }
        Ok(rows)
    }

    pub async fn in_space(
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
            .one(self.connection)
            .await
    }

    pub async fn completed(&self, task_id: &str) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::TaskId.eq(stored_id(task_id)))
            .filter(Column::Capture.eq(false))
            .filter(Column::CompletedAt.is_not_null())
            .order_by_asc(Column::Number)
            .all(self.connection)
            .await
    }

    pub async fn insert(&self, model: ActiveModel) -> Result<Model, DbErr> {
        let row = model.insert(self.connection).await?;
        if row.knowledge_id.is_none() && !row.capture {
            SearchNameRepository(self.connection).insert(&row).await?;
        }
        Ok(row)
    }

    pub async fn delete_task_agent_files(&self, task_id: &str) -> Result<Vec<Model>, DbErr> {
        self.delete_returning(Column::TaskId.eq(stored_id(task_id)))
            .await
    }

    pub async fn update(&self, model: ActiveModel) -> Result<Model, DbErr> {
        let row = model.update(self.connection).await?;
        let names = SearchNameRepository(self.connection);
        if row.capture {
            // Copies are never listed or searched.
        } else if row.knowledge_id.is_none() {
            names.rename(&row).await?;
        } else if row.knowledge_name.is_some() && self.attachment_readable(&row, None).await? {
            names.set_attachment(&row).await?;
        } else {
            names
                .remove(NameKind::File, &[(row.tenant_id, row.id)])
                .await?;
        }
        Ok(row)
    }

    /// The space of a file in the given tenant; `None` for a malformed ID or a file in another tenant.
    pub async fn space_of(&self, tenant: &str, id: &str) -> Result<Option<Uuid>, DbErr> {
        let (Some(tenant), Some(id)) = (stored_id(tenant), stored_id(id)) else {
            return Ok(None);
        };
        let space = Entity::find_by_id(id)
            .select_only()
            .column(Column::SpaceId)
            .filter(Column::TenantId.eq(tenant))
            .into_tuple::<Uuid>()
            .one(self.connection)
            .await?;
        if space.is_some() {
            return Ok(space);
        }
        Ok(super::AgentFileVersionRepository::builder()
            .connection(self.connection)
            .build()
            .by_id(id, false)
            .await?
            .filter(|version| version.tenant_id == tenant)
            .map(|version| version.space_id))
    }

    async fn delete_returning(&self, condition: Expr) -> Result<Vec<Model>, DbErr> {
        let mut rows = Entity::delete_many()
            .filter(condition)
            .exec_with_returning(self.connection)
            .await?;
        rows.sort_by_key(|row| row.id);
        let records = rows
            .iter()
            .map(|row| (row.tenant_id, row.id))
            .collect::<Vec<_>>();
        SearchNameRepository(self.connection)
            .remove(NameKind::File, &records)
            .await?;
        Ok(rows)
    }
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SpaceFileAfter {
    pub group: Uuid,
    pub completed_at: i64,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SpaceFileListRequest<'a> {
    pub tenant: Uuid,
    pub space: Uuid,
    pub task: Option<Uuid>,
    pub files: Option<&'a [Uuid]>,
    pub after: Option<SpaceFileAfter>,
    pub limit: u64,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct RankedFileListRequest<'a> {
    pub tenant: Uuid,
    pub space: Uuid,
    pub task: Option<Uuid>,
    pub files: Option<&'a [Uuid]>,
    pub extra: Option<Condition>,
    pub after: Option<(i64, Uuid)>,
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
        .filter(Column::Capture.eq(false))
        .filter(Column::CompletedAt.is_not_null())
}

pub(crate) fn non_capture_file_condition() -> SimpleExpr {
    let non_capture = Query::select()
        .expr(Expr::val(1))
        .from(Entity)
        .and_where(
            Expr::col((Entity, Column::Id)).equals((version::Entity, version::Column::FileId)),
        )
        .and_where(Expr::col((Entity, Column::Capture)).eq(false))
        .to_owned();
    Expr::exists(non_capture)
}

pub(crate) fn visible_files_query() -> Select<Entity> {
    let live_version = Query::select()
        .expr(Expr::val(1))
        .from(version::Entity)
        .and_where(
            version::Column::FileId
                .into_expr()
                .equals((Entity, Column::Id)),
        )
        .cond_where(live_version_condition())
        .to_owned();
    Entity::find().filter(listed_file_condition()).filter(
        Column::LinkAddress
            .is_not_null()
            .or(Expr::exists(live_version)),
    )
}

/// What a file's own row needs to be listed: finished and not erased with anything above it.
pub(crate) fn listed_file_condition() -> Condition {
    let mut condition = Condition::all()
        .add(Column::Capture.into_expr().eq(false))
        .add(Column::CompletedAt.into_expr().is_not_null())
        .add(published_attachment_condition());
    for (kind, column) in [
        (ScopeKind::Tenant, Column::TenantId),
        (ScopeKind::Space, Column::SpaceId),
        (ScopeKind::File, Column::Id),
    ] {
        let id = Expr::col((Entity, column));
        condition = condition.add(scope_has_tombstone(kind, id).not());
    }
    let record_id = Func::coalesce([
        Expr::col((Entity, Column::TaskId)),
        Expr::col((Entity, Column::GoalId)),
        Expr::col((Entity, Column::KnowledgeId)),
    ]);
    condition.add(scope_has_tombstone(ScopeKind::Record, record_id.into()).not())
}

/// The task, check or entry a file is listed under; the parent check lets a row have only one.
fn file_group() -> SimpleExpr {
    Func::coalesce([
        Expr::col((Entity, Column::TaskId)),
        Expr::col((Entity, Column::CheckId)),
        Expr::col((Entity, Column::KnowledgeId)),
    ])
    .into()
}

fn attachment_entry() -> Select<knowledge::Entity> {
    use knowledge::Column as Entry;
    knowledge::Entity::find()
        .select_only()
        .column(Entry::Id)
        .filter(
            Entry::TenantId
                .into_expr()
                .equals((Entity, Column::TenantId)),
        )
        .filter(Entry::SpaceId.into_expr().equals((Entity, Column::SpaceId)))
        .filter(Entry::Id.into_expr().equals((Entity, Column::KnowledgeId)))
        .filter(Entry::DeletedAt.is_null())
}

pub(crate) fn published_attachment_condition() -> Condition {
    let published_entry = attachment_entry()
        .filter(knowledge::Column::LatestVersion.is_not_null())
        .into_query();
    Condition::any().add(Column::KnowledgeId.is_null()).add(
        Condition::all()
            .add(Column::KnowledgeName.is_not_null())
            .add(Expr::exists(published_entry)),
    )
}

pub(crate) fn readable_attachment_condition(person: Uuid, roles: (&[Uuid], &[Uuid])) -> Condition {
    proposal_attachment_condition(person, roles, AttachmentAccess::Pending)
}

pub(crate) fn review_attachment_condition(person: Uuid, roles: (&[Uuid], &[Uuid])) -> Condition {
    proposal_attachment_condition(person, roles, AttachmentAccess::History)
}

enum AttachmentAccess {
    History,
    Pending,
}

fn proposal_attachment_condition(
    person: Uuid,
    (leads, contributors): (&[Uuid], &[Uuid]),
    access: AttachmentAccess,
) -> Condition {
    use proposal::Column as Proposal;
    let readable = Condition::any()
        .add(Proposal::RequestedBy.eq(person))
        .add(Column::SpaceId.is_in(leads.iter().copied()))
        .add(
            Condition::all()
                .add(Column::SpaceId.is_in(contributors.iter().copied()))
                .add(Proposal::NewRule.is_null())
                .add(Expr::exists(
                    attachment_entry()
                        .filter(knowledge::Column::Rule.eq(false))
                        .into_query(),
                )),
        );
    let proposal = proposal::Entity::find()
        .select_only()
        .column(Proposal::Id)
        .filter(
            Proposal::TenantId
                .into_expr()
                .equals((Entity, Column::TenantId)),
        )
        .filter(
            Proposal::Id
                .into_expr()
                .equals((Entity, Column::ProposalId)),
        )
        .filter(readable)
        .apply_if(
            matches!(access, AttachmentAccess::Pending).then_some("pending"),
            |query, status| query.filter(Proposal::Status.eq(status)),
        )
        .into_query();
    published_attachment_condition().add(
        Condition::all()
            .add(Column::LatestVersion.is_not_null())
            .add(Column::KnowledgeName.is_null())
            .add(Expr::exists(attachment_entry().into_query()))
            .add(Expr::exists(proposal)),
    )
}

/// What a stored version needs to be readable: finished and not erased.
pub(crate) fn live_version_condition() -> Condition {
    let id = Expr::col((version::Entity, version::Column::Id));
    Condition::all()
        .add(Expr::col((version::Entity, version::Column::CompletedAt)).is_not_null())
        .add(Expr::col((version::Entity, version::Column::ErasedAt)).is_null())
        .add(scope_has_tombstone(ScopeKind::Version, id).not())
}

fn file_name_condition(name: &str) -> Condition {
    Condition::any().add(Column::FileName.eq(name)).add(
        Column::LinkAddress.is_not_null().and(
            Column::LinkTitle.eq(name).or(Column::LinkTitle
                .is_null()
                .and(Column::LinkAddress.eq(name))),
        ),
    )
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

pub(crate) fn task_file_rank(file: &Model) -> i32 {
    if file.link_address.is_some() {
        2
    } else if file.role.as_deref() == Some("requested") {
        0
    } else {
        1
    }
}
