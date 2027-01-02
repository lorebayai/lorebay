use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{DateTime, FixedOffset};
use futures_util::TryStreamExt;
use lorebay_storage::{Scope, ScopeKind, non_removal_tombstones, scope_has_tombstone};
use sea_orm::sea_query::{
    Alias, CaseStatement, Expr, ExprTrait, Func, IntoCondition, JoinType, LockBehavior, LockType,
    Query, SelectStatement,
};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, ConnectionTrait, DbBackend, DbErr, EntityTrait,
    FromQueryResult, IntoActiveModel, Iterable, QueryFilter, QueryOrder, QuerySelect, QueryTrait,
    RelationTrait, Select, StreamTrait,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_file::{listed_file_condition, live_version_condition};
use super::file_text::{FileTextRepository, searchable_text, stale_text};
use super::{RESULT_BATCH, unique_uuids};
use crate::FileVersionState;
use crate::entity::{
    space_agent_file as file,
    space_agent_file_version::{ActiveModel, Column, Entity, Model, Relation},
};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentFileVersionRepository<'a, C> {
    pub connection: &'a C,
}

#[derive(Debug, FromQueryResult)]
pub(crate) struct FileVersionHistoryRow {
    pub id: Uuid,
    pub version_number: i64,
    pub erased_at: Option<DateTime<FixedOffset>>,
    pub tombstone_code: Option<String>,
    pub removed_by: Option<Uuid>,
    pub agent_id: Option<Uuid>,
    pub person_id: Option<Uuid>,
    pub deleted_by: Option<Uuid>,
    pub delete_reason: Option<String>,
    pub completed_at: Option<DateTime<FixedOffset>>,
    pub size: Option<i64>,
    pub content_hash: Option<String>,
    pub scanned: Option<bool>,
    pub state: Option<String>,
    pub restored_from: Option<i64>,
}

/// A live version of a named file, without the columns that can be long.
#[derive(Debug, FromQueryResult)]
pub(crate) struct NamedVersion {
    pub id: Uuid,
    pub file_id: Uuid,
    pub version_number: Option<i64>,
    pub size: Option<i64>,
    pub scanned: Option<bool>,
    pub completed_at: DateTime<FixedOffset>,
    pub file_name: String,
}

type SearchRendition = (Uuid, Uuid, i64, DateTime<FixedOffset>, String);

#[derive(Clone, Debug, FromQueryResult, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SearchVersionInfo {
    pub id: Uuid,
    pub version_number: Option<i64>,
    pub scanned: Option<bool>,
    pub state: Option<String>,
    pub agent_id: Option<Uuid>,
}

impl<C: ConnectionTrait> AgentFileVersionRepository<'_, C> {
    pub async fn insert(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.insert(self.connection).await
    }

    pub async fn update(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.update(self.connection).await
    }

    pub(crate) async fn set_attach_calls(
        &self,
        tenant: Uuid,
        ids: &[Uuid],
        call: serde_json::Value,
    ) -> Result<(), DbErr> {
        for ids in unique_uuids(ids).chunks(RESULT_BATCH) {
            Entity::update_many()
                .set(ActiveModel {
                    attach_call: sea_orm::Set(Some(call.clone())),
                    ..Default::default()
                })
                .filter(Column::TenantId.eq(tenant))
                .filter(Column::Id.is_in(ids.iter().copied()))
                .exec(self.connection)
                .await?;
        }
        Ok(())
    }

    pub async fn by_id(&self, id: Uuid, lock: bool) -> Result<Option<Model>, DbErr> {
        self.one_version(Entity::find_by_id(id), lock.then_some(LockType::Update))
            .await
    }

    pub(crate) async fn in_tenant_by_id(
        &self,
        (tenant, id): (Uuid, Uuid),
        lock: Option<LockType>,
    ) -> Result<Option<Model>, DbErr> {
        let query = Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::Id.eq(id));
        self.one_version(query, lock).await
    }

    async fn one_version(
        &self,
        mut query: Select<Entity>,
        lock: Option<LockType>,
    ) -> Result<Option<Model>, DbErr> {
        if let Some(lock) = lock
            && self.connection.get_database_backend() == DbBackend::Postgres
        {
            query = query.lock(lock);
        }
        query.one(self.connection).await
    }

    pub async fn by_ids(&self, ids: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        let mut rows = Vec::new();
        for ids in unique_uuids(ids).chunks(RESULT_BATCH) {
            rows.extend(
                Entity::find()
                    .filter(Column::Id.is_in(ids.iter().copied()))
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(rows)
    }

    pub(crate) async fn search_version_info(
        &self,
        ids: &[Uuid],
    ) -> Result<HashMap<Uuid, SearchVersionInfo>, DbErr> {
        let mut out = HashMap::new();
        for chunk in unique_uuids(ids).chunks(RESULT_BATCH) {
            let rows = Entity::find()
                .select_only()
                .columns([
                    Column::Id,
                    Column::VersionNumber,
                    Column::Scanned,
                    Column::State,
                    Column::AgentId,
                ])
                .filter(Column::Id.is_in(chunk.iter().copied()))
                .into_model::<SearchVersionInfo>()
                .all(self.connection)
                .await?;
            for row in rows {
                out.insert(row.id, row);
            }
        }
        Ok(out)
    }

    pub(crate) async fn text_index_page(
        &self,
        after: Option<Uuid>,
        stale: Option<i64>,
    ) -> Result<Vec<Model>, DbErr> {
        let mut query = Entity::find()
            .filter(live_version_condition())
            .filter(super::agent_file::non_capture_file_condition())
            .filter(Column::TextStorageKey.is_not_null())
            .filter(searchable_text())
            .filter(Column::TaskId.is_not_null())
            .filter(stale.map_or_else(|| Column::TextIndexedAt.is_null(), stale_text));
        for (kind, column) in [
            (ScopeKind::Tenant, Column::TenantId),
            (ScopeKind::Space, Column::SpaceId),
            (ScopeKind::Record, Column::TaskId),
            (ScopeKind::File, Column::FileId),
        ] {
            query = query.filter(scope_has_tombstone(kind, column.into_expr()).not());
        }
        if let Some(after) = after {
            query = query.filter(Column::Id.gt(after));
        }
        query
            .order_by_asc(Column::Id)
            .limit(RESULT_BATCH as u64)
            .all(self.connection)
            .await
    }

    pub(crate) async fn lock_for_text_index(&self, id: Uuid) -> Result<Option<Model>, DbErr> {
        let mut query = Entity::find_by_id(id)
            .filter(live_version_condition())
            .filter(super::agent_file::non_capture_file_condition())
            .filter(searchable_text())
            .filter(Column::TextStorageKey.is_not_null());
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock(LockType::NoKeyUpdate);
        }
        query.one(self.connection).await
    }

    pub(crate) async fn visit_search_renditions(
        &self,
        (tenant, space): (Uuid, Uuid),
        filter_files: Option<&[Uuid]>,
        mut visit: impl FnMut(SearchRendition),
    ) -> Result<(), DbErr>
    where
        C: StreamTrait + Send,
    {
        match filter_files {
            None => {
                self.stream_search_renditions((tenant, space), None, &mut visit)
                    .await
            }
            Some([]) => Ok(()),
            Some(ids) => {
                for chunk in unique_uuids(ids).chunks(RESULT_BATCH) {
                    self.stream_search_renditions((tenant, space), Some(chunk), &mut visit)
                        .await?;
                }
                Ok(())
            }
        }
    }

    async fn stream_search_renditions(
        &self,
        (tenant, space): (Uuid, Uuid),
        ids: Option<&[Uuid]>,
        visit: &mut impl FnMut(SearchRendition),
    ) -> Result<(), DbErr>
    where
        C: StreamTrait + Send,
    {
        let mut query = Entity::find()
            .select_only()
            .columns([
                Column::Id,
                Column::FileId,
                Column::VersionNumber,
                Column::CompletedAt,
                Column::Text,
            ])
            .join(JoinType::InnerJoin, Relation::SpaceAgentFile1.def())
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::SpaceId.eq(space))
            .filter(file::Column::TenantId.eq(tenant))
            .filter(file::Column::SpaceId.eq(space))
            .filter(file::Column::TaskId.is_not_null())
            .filter(Column::Text.is_not_null())
            .filter(live_version_condition())
            .filter(listed_file_condition());
        if let Some(ids) = ids {
            query = query.filter(Column::FileId.is_in(ids.iter().copied()));
        }
        let mut rows = query
            .into_tuple::<SearchRendition>()
            .stream(self.connection)
            .await?;
        while let Some(row) = rows.try_next().await? {
            visit(row);
        }
        Ok(())
    }

    /// Up to `limit` versions of named files outside erased scopes, newest completed first,
    /// from past the `(completed_at, id)` of `before`.
    pub async fn newest_named(
        &self,
        before: Option<(DateTime<FixedOffset>, Uuid)>,
        limit: u64,
    ) -> Result<Vec<NamedVersion>, DbErr> {
        let record_id = Func::coalesce([
            Expr::col((Entity, Column::TaskId)),
            Expr::col((Entity, Column::GoalId)),
            Expr::col((Entity, Column::KnowledgeId)),
        ]);
        let mut query = live_versions()
            .filter(scope_has_tombstone(ScopeKind::Tenant, Column::TenantId.into_expr()).not())
            .filter(scope_has_tombstone(ScopeKind::Space, Column::SpaceId.into_expr()).not())
            .filter(scope_has_tombstone(ScopeKind::Record, record_id.into()).not())
            .filter(scope_has_tombstone(ScopeKind::File, Column::FileId.into_expr()).not())
            .filter(scope_has_tombstone(ScopeKind::Version, Column::Id.into_expr()).not());
        if let Some((completed_at, id)) = before {
            query = query.filter(
                Expr::tuple([
                    Expr::col((Entity, Column::CompletedAt)),
                    Expr::col((Entity, Column::Id)),
                ])
                .lt(Expr::tuple([Expr::val(completed_at), Expr::val(id)])),
            );
        }
        let file_rel = Entity::belongs_to(file::Entity)
            .from(Column::FileId)
            .to(file::Column::Id)
            .on_condition(|left, right| {
                Expr::col((left, Column::TenantId))
                    .equals((right, file::Column::TenantId))
                    .into_condition()
            })
            .into();
        query
            .join(JoinType::InnerJoin, file_rel)
            .filter(file::Column::FileName.is_not_null())
            .filter(super::published_attachment_condition())
            .select_only()
            .columns([
                Column::Id,
                Column::FileId,
                Column::VersionNumber,
                Column::Size,
                Column::Scanned,
                Column::CompletedAt,
            ])
            .column(file::Column::FileName)
            .order_by_desc(Column::CompletedAt)
            .order_by_desc(Column::Id)
            .limit(limit)
            .into_model::<NamedVersion>()
            .all(self.connection)
            .await
    }

    pub async fn live_in_tenant(&self, tenant: Uuid, ids: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        let unique = super::unique_uuids(ids);
        let mut rows = Vec::new();
        for chunk in unique.chunks(super::RESULT_BATCH) {
            rows.extend(
                live_versions()
                    .filter(Column::TenantId.eq(tenant))
                    .filter(Column::Id.is_in(chunk.iter().copied()))
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(rows)
    }

    pub async fn ids_for_file(&self, tenant: Uuid, file_id: Uuid) -> Result<Vec<Uuid>, DbErr> {
        Entity::find()
            .select_only()
            .column(Column::Id)
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::FileId.eq(file_id))
            .into_tuple::<Uuid>()
            .all(self.connection)
            .await
    }

    pub async fn by_file_and_number(
        &self,
        file: Uuid,
        number: i64,
    ) -> Result<Option<Model>, DbErr> {
        numbered_file_version(file, number)
            .one(self.connection)
            .await
    }

    pub(crate) async fn in_tenant_by_file_and_number(
        &self,
        (tenant, file): (Uuid, Uuid),
        number: i64,
    ) -> Result<Option<Model>, DbErr> {
        numbered_file_version(file, number)
            .filter(Column::TenantId.eq(tenant))
            .one(self.connection)
            .await
    }

    pub async fn history(
        &self,
        file: Uuid,
        latest: i64,
    ) -> Result<Vec<FileVersionHistoryRow>, DbErr> {
        Entity::find()
            .select_only()
            .columns([
                Column::Id,
                Column::VersionNumber,
                Column::ErasedAt,
                Column::TombstoneCode,
                Column::RemovedBy,
                Column::AgentId,
                Column::PersonId,
                Column::DeletedBy,
                Column::DeleteReason,
                Column::CompletedAt,
                Column::Size,
                Column::ContentHash,
                Column::Scanned,
                Column::State,
                Column::RestoredFrom,
            ])
            .filter(Column::FileId.eq(file))
            .filter(Column::VersionNumber.lte(latest))
            .order_by_desc(Column::VersionNumber)
            .into_model::<FileVersionHistoryRow>()
            .all(self.connection)
            .await
    }

    pub async fn current_for_files(
        &self,
        files: &[file::Model],
    ) -> Result<HashMap<Uuid, Model>, DbErr> {
        self.latest_matching(files, Entity::find()).await
    }

    pub(crate) async fn lock_latest_for_files(
        &self,
        files: &[file::Model],
    ) -> Result<HashMap<Uuid, Model>, DbErr> {
        let mut query = Entity::find().order_by_asc(Column::Id);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock_exclusive();
        }
        self.latest_matching(files, query).await
    }

    pub async fn latest_live_for_files(
        &self,
        files: &[file::Model],
    ) -> Result<HashMap<Uuid, Model>, DbErr> {
        let mut found = HashMap::new();
        for (tenant, files) in files_by_tenant(files) {
            let query = Entity::find().filter(Column::TenantId.eq(tenant));
            found.extend(self.live_matching(tenant, &files, query).await?);
        }
        Ok(found)
    }

    pub(crate) async fn latest_without_renditions(
        &self,
        files: &[file::Model],
    ) -> Result<HashMap<Uuid, Model>, DbErr> {
        self.latest_matching(files, without_renditions_select())
            .await
    }

    pub(crate) async fn latest_for_search(
        &self,
        (tenant, space): (Uuid, Uuid),
        files: &[file::Model],
        filter_files: Option<&[Uuid]>,
    ) -> Result<HashMap<Uuid, Model>, DbErr> {
        if files.is_empty() {
            return Ok(HashMap::new());
        }
        let mut current = HashMap::new();
        match filter_files {
            None => {
                let wanted: HashSet<Uuid> = files.iter().map(|file| file.id).collect();
                let rows = self.latest_for_search_query(tenant, space, None).await?;
                current.extend(
                    rows.into_iter()
                        .filter(|row| wanted.contains(&row.file_id))
                        .map(|row| (row.file_id, row)),
                );
            }
            Some([]) => {}
            Some(ids) => {
                for chunk in unique_uuids(ids).chunks(RESULT_BATCH) {
                    let rows = self
                        .latest_for_search_query(tenant, space, Some(chunk))
                        .await?;
                    current.extend(rows.into_iter().map(|row| (row.file_id, row)));
                }
            }
        }
        let missing: Vec<Uuid> = files
            .iter()
            .filter(|file| file.link_address.is_none() && !current.contains_key(&file.id))
            .map(|file| file.id)
            .collect();
        if !missing.is_empty() {
            self.extend_latest_fallback(
                tenant,
                &missing,
                without_renditions_select().filter(Column::TenantId.eq(tenant)),
                &mut current,
            )
            .await?;
        }
        Ok(current)
    }

    async fn latest_for_search_query(
        &self,
        tenant: Uuid,
        space: Uuid,
        ids: Option<&[Uuid]>,
    ) -> Result<Vec<Model>, DbErr> {
        let mut query = without_renditions_select()
            .join(JoinType::InnerJoin, Relation::SpaceAgentFile1.def())
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::SpaceId.eq(space))
            .filter(Column::TaskId.is_not_null())
            .filter(file::Column::TenantId.eq(tenant))
            .filter(file::Column::SpaceId.eq(space))
            .filter(file::Column::TaskId.is_not_null())
            .filter(
                Expr::col((Entity, Column::VersionNumber))
                    .equals((file::Entity, file::Column::LatestVersion)),
            )
            .filter(live_version_condition());
        if let Some(ids) = ids {
            query = query.filter(Column::FileId.is_in(ids.iter().copied()));
        }
        query.all(self.connection).await
    }

    async fn latest_matching(
        &self,
        files: &[file::Model],
        query: Select<Entity>,
    ) -> Result<HashMap<Uuid, Model>, DbErr> {
        let mut found = HashMap::new();
        for (tenant, files) in files_by_tenant(files) {
            let current = self
                .latest_for_tenant(tenant, &files, query.clone())
                .await?;
            found.extend(current);
        }
        Ok(found)
    }

    async fn latest_for_tenant(
        &self,
        tenant: Uuid,
        files: &[&file::Model],
        query: Select<Entity>,
    ) -> Result<HashMap<Uuid, Model>, DbErr> {
        let query = query.filter(Column::TenantId.eq(tenant));
        let mut latest: Vec<_> = files
            .iter()
            .filter_map(|file| Some((file.id, file.latest_version?)))
            .collect();
        latest.sort_unstable();
        latest.dedup();
        let mut current: HashMap<_, _> = self
            .file_number_rows(&latest, query.clone())
            .await?
            .into_values()
            .map(|row| (row.file_id, row))
            .collect();
        current.extend(self.live_matching(tenant, files, query).await?);
        Ok(current)
    }

    async fn live_matching(
        &self,
        tenant: Uuid,
        files: &[&file::Model],
        query: Select<Entity>,
    ) -> Result<HashMap<Uuid, Model>, DbErr> {
        let mut current = HashMap::new();
        let ids: Vec<Uuid> = files.iter().map(|file| file.id).collect();
        self.extend_latest_fallback(tenant, &ids, query, &mut current)
            .await?;
        Ok(current)
    }

    async fn extend_latest_fallback(
        &self,
        tenant: Uuid,
        ids: &[Uuid],
        query: Select<Entity>,
        current: &mut HashMap<Uuid, Model>,
    ) -> Result<(), DbErr> {
        for chunk in ids.chunks(RESULT_BATCH) {
            let newest = live_versions()
                .filter(Column::TenantId.eq(tenant))
                .filter(Column::FileId.is_in(chunk.iter().copied()))
                .filter(
                    scope_has_tombstone(ScopeKind::Version, Expr::col((Entity, Column::Id))).not(),
                )
                .select_only()
                .column(Column::FileId)
                .column_as(Column::VersionNumber.max(), Column::VersionNumber)
                .group_by(Column::FileId)
                .into_query();
            let rows = query
                .clone()
                .filter(
                    Expr::tuple([Expr::col(Column::FileId), Expr::col(Column::VersionNumber)])
                        .in_subquery(newest),
                )
                .all(self.connection)
                .await?;
            current.extend(rows.into_iter().map(|row| (row.file_id, row)));
        }
        Ok(())
    }

    pub async fn by_file_and_numbers(
        &self,
        versions: &[(Uuid, i64)],
    ) -> Result<HashMap<(Uuid, i64), Model>, DbErr> {
        self.file_number_rows(versions, Entity::find()).await
    }

    /// Live deliverable versions (agent-stored or lead-restored) for `file_ids`.
    pub async fn live_deliverables_for_files(
        &self,
        tenant: Uuid,
        file_ids: &[Uuid],
    ) -> Result<Vec<Model>, DbErr> {
        let mut rows = Vec::new();
        for chunk in unique_uuids(file_ids).chunks(super::RESULT_BATCH) {
            rows.extend(
                live_versions()
                    .filter(Column::TenantId.eq(tenant))
                    .filter(Column::FileId.is_in(chunk.iter().copied()))
                    .filter(Column::VersionNumber.is_not_null())
                    .filter(Column::TombstoneCode.is_null())
                    .filter(
                        scope_has_tombstone(ScopeKind::Version, Expr::col((Entity, Column::Id)))
                            .not(),
                    )
                    .filter(
                        Condition::any()
                            .add(Column::AgentId.is_not_null())
                            .add(Column::RestoredAgentId.is_not_null()),
                    )
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(rows)
    }

    pub async fn live_numbers_for_files(
        &self,
        tenant_id: Uuid,
        file_ids: &[Uuid],
    ) -> Result<HashMap<Uuid, HashSet<i64>>, DbErr> {
        let mut live: HashMap<Uuid, HashSet<i64>> = HashMap::new();
        for chunk in unique_uuids(file_ids).chunks(super::RESULT_BATCH) {
            let rows = live_versions()
                .select_only()
                .columns([Column::FileId, Column::VersionNumber])
                .filter(Column::TenantId.eq(tenant_id))
                .filter(Column::FileId.is_in(chunk.iter().copied()))
                .filter(Column::TombstoneCode.is_null())
                .filter(
                    scope_has_tombstone(ScopeKind::Version, Expr::col((Entity, Column::Id))).not(),
                )
                .into_tuple::<(Uuid, Option<i64>)>()
                .all(self.connection)
                .await?;
            for (file_id, version_number) in rows {
                if let Some(number) = version_number {
                    live.entry(file_id).or_default().insert(number);
                }
            }
        }
        Ok(live)
    }

    async fn file_number_rows(
        &self,
        versions: &[(Uuid, i64)],
        query: Select<Entity>,
    ) -> Result<HashMap<(Uuid, i64), Model>, DbErr> {
        let mut result = HashMap::new();
        for chunk in versions.chunks(super::RESULT_BATCH) {
            let conditions = chunk
                .iter()
                .fold(Condition::any(), |conditions, (file, number)| {
                    conditions.add(
                        Column::FileId
                            .eq(*file)
                            .and(Column::VersionNumber.eq(*number)),
                    )
                });
            for row in query
                .clone()
                .filter(conditions)
                .all(self.connection)
                .await?
            {
                if let Some(number) = row.version_number {
                    result.insert((row.file_id, number), row);
                }
            }
        }
        Ok(result)
    }

    pub(crate) async fn rendition_texts(
        &self,
        (tenant, space): (Uuid, Uuid),
        versions: &[Uuid],
    ) -> Result<HashMap<Uuid, String>, DbErr> {
        let mut texts = HashMap::new();
        for ids in unique_uuids(versions).chunks(RESULT_BATCH) {
            texts.extend(
                Entity::find()
                    .select_only()
                    .columns([Column::Id, Column::Text])
                    .filter(Column::TenantId.eq(tenant))
                    .filter(Column::SpaceId.eq(space))
                    .filter(Column::Id.is_in(ids.iter().copied()))
                    .filter(Column::Text.is_not_null())
                    .filter(live_version_condition())
                    .into_tuple::<(Uuid, String)>()
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(texts)
    }

    pub async fn lock_for_completion(
        &self,
        candidate: &Model,
        previous: Option<i64>,
    ) -> Result<Option<Model>, DbErr> {
        let mut ids = vec![candidate.id];
        if let Some(number) = previous {
            ids.extend(
                Entity::find()
                    .filter(Column::TenantId.eq(candidate.tenant_id))
                    .filter(Column::FileId.eq(candidate.file_id))
                    .filter(Column::VersionNumber.eq(number))
                    .filter(supersedable_versions())
                    .select_only()
                    .column(Column::Id)
                    .into_tuple::<Uuid>()
                    .one(self.connection)
                    .await?,
            );
        }
        Ok(self
            .lock_matching(
                Condition::all()
                    .add(Column::TenantId.eq(candidate.tenant_id))
                    .add(Column::Id.is_in(ids)),
            )
            .await?
            .into_iter()
            .find(|row| row.id == candidate.id))
    }

    pub async fn supersede_latest(
        &self,
        (tenant, file): (Uuid, Uuid),
        number: i64,
    ) -> Result<(), DbErr> {
        Entity::update_many()
            .col_expr(
                Column::State,
                Expr::value(FileVersionState::Superseded.as_str()),
            )
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::FileId.eq(file))
            .filter(Column::VersionNumber.eq(number))
            .filter(supersedable_versions())
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn promote_task_drafts_to_final(
        &self,
        task: Uuid,
        ids: &[Uuid],
    ) -> Result<(), DbErr> {
        let mut ids = ids.to_vec();
        ids.sort_unstable();
        for chunk in ids.chunks(super::RESULT_BATCH) {
            self.lock_ids(chunk.to_vec()).await?;
            Entity::update_many()
                .col_expr(Column::State, Expr::value(FileVersionState::Final.as_str()))
                .filter(Column::TaskId.eq(task))
                .filter(Column::Id.is_in(chunk.iter().copied()))
                .filter(live_drafts())
                .exec(self.connection)
                .await?;
        }
        Ok(())
    }

    pub async fn promote_person_task_drafts(
        &self,
        (tenant, space, task): (Uuid, Uuid, Uuid),
    ) -> Result<(), DbErr> {
        let drafts = Entity::find()
            .select_only()
            .column(Column::Id)
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::SpaceId.eq(space))
            .filter(Column::TaskId.eq(task))
            .filter(Column::AgentId.is_null())
            .filter(live_drafts())
            .into_tuple::<Uuid>()
            .all(self.connection)
            .await?;
        self.promote_task_drafts_to_final(task, &drafts).await
    }

    pub async fn latest_live_version(
        &self,
        scope: (Uuid, Uuid),
    ) -> Result<Option<(Uuid, i64)>, DbErr> {
        self.latest_live_version_excluding(scope, &[]).await
    }

    pub async fn latest_live_version_excluding(
        &self,
        (tenant, file): (Uuid, Uuid),
        exclude: &[Uuid],
    ) -> Result<Option<(Uuid, i64)>, DbErr> {
        let query = live_file_versions(file).filter(Column::TenantId.eq(tenant));
        let query = if exclude.is_empty() {
            query
        } else {
            query.filter(Column::Id.is_not_in(exclude.iter().copied()))
        };
        self.latest_version_matching(query).await
    }

    /// Newest kept version visible to pins (which keep `Removal` tombstones until scrubbed).
    pub async fn latest_pin_visible_version(
        &self,
        (tenant, file): (Uuid, Uuid),
    ) -> Result<Option<(Uuid, i64)>, DbErr> {
        let query = Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::FileId.eq(file))
            .filter(Column::CompletedAt.is_not_null())
            .filter(Column::ErasedAt.is_null())
            .filter(Expr::not_exists(non_removal_tombstones(
                ScopeKind::Version,
                Expr::col((Entity, Column::Id)),
            )));
        self.latest_version_matching(query).await
    }

    async fn latest_version_matching(
        &self,
        query: Select<Entity>,
    ) -> Result<Option<(Uuid, i64)>, DbErr> {
        query
            .select_only()
            .columns([Column::Id, Column::VersionNumber])
            .order_by_desc(Column::VersionNumber)
            .into_tuple()
            .one(self.connection)
            .await
    }

    pub async fn delete_for_task(&self, task: Uuid) -> Result<Vec<Model>, DbErr> {
        self.delete_matching(Column::TaskId.eq(task)).await
    }

    pub(crate) async fn lock_knowledge_versions(
        &self,
        tenant: Uuid,
        entry: Uuid,
    ) -> Result<Vec<Model>, DbErr> {
        let mut query = Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::KnowledgeId.eq(entry))
            .order_by_asc(Column::Id);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock_exclusive();
        }
        query.all(self.connection).await
    }

    async fn delete_matching(&self, condition: Expr) -> Result<Vec<Model>, DbErr> {
        self.delete_indexed_text(condition.clone()).await?;
        Entity::delete_many()
            .filter(condition)
            .exec_with_returning(self.connection)
            .await
    }

    pub async fn delete_ids(&self, ids: Vec<Uuid>) -> Result<(), DbErr> {
        self.delete_rows(Column::Id.is_in(ids)).await
    }

    pub(crate) async fn delete_ids_in_tenant(
        &self,
        tenant: Uuid,
        ids: Vec<Uuid>,
    ) -> Result<(), DbErr> {
        self.delete_rows(Column::TenantId.eq(tenant).and(Column::Id.is_in(ids)))
            .await
    }

    async fn delete_rows(&self, condition: Expr) -> Result<(), DbErr> {
        self.delete_indexed_text(condition.clone()).await?;
        Entity::delete_many()
            .filter(condition)
            .exec(self.connection)
            .await?;
        Ok(())
    }

    async fn delete_indexed_text(&self, condition: Expr) -> Result<(), DbErr> {
        let mut query = Entity::find()
            .select_only()
            .columns([Column::TenantId, Column::Id])
            .filter(condition)
            .order_by_asc(Column::Id);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock_exclusive();
        }
        let mut tenants = BTreeMap::<Uuid, Vec<Uuid>>::new();
        for (tenant, version) in query
            .into_tuple::<(Uuid, Uuid)>()
            .all(self.connection)
            .await?
        {
            tenants.entry(tenant).or_default().push(version);
        }
        let text = FileTextRepository(self.connection);
        for (tenant, ids) in tenants {
            text.delete(tenant, &ids).await?;
        }
        Ok(())
    }

    pub async fn lock_ids(&self, ids: Vec<Uuid>) -> Result<Vec<Model>, DbErr> {
        self.lock_matching(Condition::all().add(Column::Id.is_in(ids)))
            .await
    }

    async fn lock_matching(&self, condition: Condition) -> Result<Vec<Model>, DbErr> {
        let mut query = Entity::find().filter(condition).order_by_asc(Column::Id);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock_exclusive();
        }
        query.all(self.connection).await
    }

    pub async fn ranged_versions(
        &self,
        scope: &Scope,
        from: Option<Uuid>,
        to: Option<Uuid>,
        limit: u64,
    ) -> Result<Vec<(Uuid, Uuid, Uuid, Uuid)>, DbErr> {
        let mut query = Entity::find();
        query = match scope.kind {
            ScopeKind::Tenant => query.filter(Column::TenantId.eq(scope.id)),
            ScopeKind::Space => query.filter(Column::SpaceId.eq(scope.id)),
            ScopeKind::Record => query.filter(
                Condition::any()
                    .add(Column::TaskId.eq(scope.id))
                    .add(Column::GoalId.eq(scope.id)),
            ),
            ScopeKind::File => query.filter(Column::FileId.eq(scope.id)),
            ScopeKind::Version => query.filter(Column::Id.eq(scope.id)),
            _ => return Ok(Vec::new()),
        };
        query = query
            .apply_if(from, |query, id| query.filter(Column::Id.gt(id)))
            .apply_if(to, |query, id| query.filter(Column::Id.lte(id)));
        if scope.kind == ScopeKind::Version {
            query = query.filter(Column::ErasedAt.is_null());
        }
        query
            .select_only()
            .columns([
                Column::Id,
                Column::FileId,
                Column::TenantId,
                Column::SpaceId,
            ])
            .order_by_asc(Column::Id)
            .limit(limit)
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub async fn has_children_for_files(&self, files: &[Uuid]) -> Result<HashSet<Uuid>, DbErr> {
        Ok(Entity::find()
            .select_only()
            .column(Column::FileId)
            .distinct()
            .filter(Column::FileId.is_in(files.iter().copied()))
            .into_tuple()
            .all(self.connection)
            .await?
            .into_iter()
            .collect())
    }

    pub async fn scrub_erased(
        &self,
        row: Model,
        at: DateTime<FixedOffset>,
        tombstone_code: String,
    ) -> Result<(), DbErr> {
        self.scrub_erased_with_actor(row, at, tombstone_code, None)
            .await
    }

    pub async fn scrub_erased_with_actor(
        &self,
        row: Model,
        at: DateTime<FixedOffset>,
        tombstone_code: String,
        removed_by: Option<Uuid>,
    ) -> Result<(), DbErr> {
        let deleted_by = row.deleted_by;
        let delete_reason = row.delete_reason.clone();
        FileTextRepository(self.connection)
            .delete(row.tenant_id, &[row.id])
            .await?;
        let mut row = row.into_active_model();
        row.deleted_by = sea_orm::Set(deleted_by);
        row.delete_reason = sea_orm::Set(delete_reason);
        self.update(erased_values(row, at, tombstone_code, removed_by))
            .await?;
        Ok(())
    }

    pub async fn scrub_erased_many(
        &self,
        (tenant, ids): (Uuid, &[Uuid]),
        (at, tombstone_code): (DateTime<FixedOffset>, &str),
        removed_by: Option<Uuid>,
    ) -> Result<(), DbErr> {
        let ids = unique_uuids(ids);
        FileTextRepository(self.connection)
            .delete(tenant, &ids)
            .await?;
        let row = erased_values(Default::default(), at, tombstone_code.into(), removed_by);
        for ids in ids.chunks(RESULT_BATCH) {
            Entity::update_many()
                .set(row.clone())
                .filter(Column::TenantId.eq(tenant))
                .filter(Column::Id.is_in(ids.iter().copied()))
                .exec(self.connection)
                .await?;
        }
        Ok(())
    }

    pub async fn scrub_deleted(
        &self,
        (tenant, ids): (Uuid, &[Uuid]),
        (at, tombstone_code): (DateTime<FixedOffset>, &str),
        deleted_by: Uuid,
        reason: &str,
    ) -> Result<(), DbErr> {
        let ids = unique_uuids(ids);
        FileTextRepository(self.connection)
            .delete(tenant, &ids)
            .await?;
        let row = ActiveModel {
            deleted_by: sea_orm::Set(Some(deleted_by)),
            delete_reason: sea_orm::Set(Some(reason.to_owned())),
            ..Default::default()
        };
        let row = erased_values(row, at, tombstone_code.into(), None);
        for ids in ids.chunks(RESULT_BATCH) {
            Entity::update_many()
                .set(row.clone())
                .filter(Column::TenantId.eq(tenant))
                .filter(Column::Id.is_in(ids.iter().copied()))
                .exec(self.connection)
                .await?;
        }
        Ok(())
    }

    /// Expires the agent's open stores, so they take no more bytes and the cleanup ends them.
    pub async fn expire_agent_stores(
        &self,
        tenant: Uuid,
        agent: Uuid,
        at: DateTime<FixedOffset>,
    ) -> Result<(), DbErr> {
        Entity::update_many()
            .col_expr(Column::ExpiresAt, Expr::value(at))
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::AgentId.eq(agent))
            .filter(Column::CompletedAt.is_null())
            .filter(Column::RefusedAt.is_null())
            .filter(Column::ExpiresAt.gt(at))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn expired_store(
        &self,
        before: DateTime<FixedOffset>,
        after: Option<Uuid>,
    ) -> Result<Option<(Uuid, Uuid, Uuid)>, DbErr> {
        let mut query = Entity::find()
            .select_only()
            .column(Column::Id)
            .column(Column::TenantId)
            .column(Column::FileId)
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
    pub async fn trim_candidates(
        &self,
        space: Uuid,
        after: Option<Uuid>,
        limit: u64,
    ) -> Result<Vec<(Uuid, i64)>, DbErr> {
        let mut query = Entity::find()
            .select_only()
            .column(Column::Id)
            .column(Column::Size)
            .filter(Column::SpaceId.eq(space))
            .filter(trim_candidate_condition());
        if let Some(after) = after {
            query = query.filter(Column::Id.gt(after));
        }
        query
            .order_by_asc(Column::Id)
            .limit(limit)
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub async fn trim_stay_counts(&self, tenant: Uuid, space: Uuid) -> Result<(i64, i64), DbErr> {
        let count = |condition| Func::count(CaseStatement::new().case(condition, 1));
        let file_rel = Entity::belongs_to(file::Entity)
            .from((Column::TenantId, Column::SpaceId, Column::FileId))
            .to((
                file::Column::TenantId,
                file::Column::SpaceId,
                file::Column::Id,
            ))
            .into();
        Entity::find()
            .select_only()
            .expr_as(count(Expr::not_exists(newer_version_query())), "newest")
            .expr_as(count(Expr::exists(newer_version_query())), "protected")
            .join(JoinType::InnerJoin, file_rel)
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::SpaceId.eq(space))
            .filter(listed_file_condition())
            .filter(trim_live_condition())
            .filter(trim_candidate_condition().not())
            .into_tuple()
            .one(self.connection)
            .await
            .map(Option::unwrap_or_default)
    }

    pub async fn trim_live_ids(&self, space: Uuid, ids: &[Uuid]) -> Result<Vec<Uuid>, DbErr> {
        Entity::find()
            .select_only()
            .column(Column::Id)
            .filter(Column::SpaceId.eq(space))
            .filter(Column::Id.is_in(ids.iter().copied()))
            .filter(trim_live_condition())
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub async fn trim_eligible(&self, space: Uuid, ids: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::SpaceId.eq(space))
            .filter(Column::Id.is_in(ids.iter().copied()))
            .filter(trim_candidate_condition())
            .order_by_asc(Column::Id)
            .all(self.connection)
            .await
    }
}

fn files_by_tenant(files: &[file::Model]) -> BTreeMap<Uuid, Vec<&file::Model>> {
    let mut by_tenant = BTreeMap::<_, Vec<_>>::new();
    for file in files {
        by_tenant.entry(file.tenant_id).or_default().push(file);
    }
    by_tenant
}

pub(crate) fn live_versions() -> Select<Entity> {
    Entity::find()
        .filter(Column::ErasedAt.is_null())
        .filter(Column::CompletedAt.is_not_null())
}

fn without_renditions_select() -> Select<Entity> {
    Entity::find()
        .select_only()
        .columns(Column::iter().filter(|column| !matches!(column, Column::Text)))
        .expr_as(Expr::val(None::<String>), Column::Text)
}

fn erased_values(
    mut row: ActiveModel,
    at: DateTime<FixedOffset>,
    tombstone_code: String,
    removed_by: Option<Uuid>,
) -> ActiveModel {
    row.erased_at = sea_orm::Set(Some(at));
    row.tombstone_code = sea_orm::Set(Some(tombstone_code));
    row.removed_by = sea_orm::Set(removed_by);
    row.attach_call = sea_orm::Set(None);
    row.chosen_name = sea_orm::Set(None);
    row.agent_id = sea_orm::Set(None);
    row.person_id = sea_orm::Set(None);
    row.person_sign_in_id = sea_orm::Set(None);
    row.summary = sea_orm::Set(None);
    row.role = sea_orm::Set(None);
    row.text = sea_orm::Set(None);
    row.storage_key = sea_orm::Set(None);
    row.size = sea_orm::Set(None);
    row.content_hash = sea_orm::Set(None);
    row.state = sea_orm::Set(None);
    row.scanned = sea_orm::Set(None);
    row.text_storage_key = sea_orm::Set(None);
    row.text_indexed_at = sea_orm::Set(None);
    row.text_visibility_verified = sea_orm::Set(None);
    row.text_size = sea_orm::Set(None);
    row.text_lines = sea_orm::Set(None);
    row.hidden_runs = sea_orm::Set(None);
    row.declared_size = sea_orm::Set(None);
    row.received = sea_orm::Set(None);
    row.multipart = sea_orm::Set(None);
    row.expires_at = sea_orm::Set(None);
    row.created_at = sea_orm::Set(None);
    row.completed_at = sea_orm::Set(None);
    row.refused_at = sea_orm::Set(None);
    row.end_code = sea_orm::Set(None);
    row.end_values = sea_orm::Set(None);
    row.restored_from = sea_orm::Set(None);
    row.restored_agent_id = sea_orm::Set(None);
    row
}

fn live_drafts() -> Condition {
    Condition::all()
        .add(Column::State.eq(FileVersionState::Draft.as_str()))
        .add(Column::ErasedAt.is_null())
}

fn supersedable_versions() -> Condition {
    Condition::all()
        .add(Column::ErasedAt.is_null())
        .add(Column::RestoredFrom.is_null())
        .add(
            Column::State
                .eq(FileVersionState::Draft.as_str())
                .or(Column::AgentId.is_null()),
        )
}

pub(crate) fn live_file_versions(file: Uuid) -> Select<Entity> {
    Entity::find()
        .filter(Column::FileId.eq(file))
        .filter(Column::CompletedAt.is_not_null())
        .filter(Column::ErasedAt.is_null())
        .filter(scope_has_tombstone(ScopeKind::Version, Expr::col((Entity, Column::Id))).not())
}

fn numbered_file_version(file: Uuid, number: i64) -> Select<Entity> {
    Entity::find()
        .filter(Column::FileId.eq(file))
        .filter(Column::VersionNumber.eq(number))
}

fn trim_candidate_condition() -> Condition {
    use crate::entity::{space_pin as pin, space_task_result_deliverable as held};
    let held = Query::select()
        .expr(Expr::val(1))
        .from(held::Entity)
        .and_where(
            Expr::col((held::Entity, held::Column::TenantId))
                .eq(Expr::col((Entity, Column::TenantId))),
        )
        .and_where(
            Expr::col((held::Entity, held::Column::FileId)).eq(Expr::col((Entity, Column::FileId))),
        )
        .and_where(
            Expr::col((held::Entity, held::Column::FileVersionNumber))
                .eq(Expr::col((Entity, Column::VersionNumber))),
        )
        .to_owned();
    let pins = Query::select()
        .expr(Expr::val(1))
        .from(pin::Entity)
        .and_where(
            Expr::col((pin::Entity, pin::Column::TenantId))
                .eq(Expr::col((Entity, Column::TenantId))),
        )
        .and_where(
            Expr::col((pin::Entity, pin::Column::VersionId)).eq(Expr::col((Entity, Column::Id))),
        )
        .to_owned();
    trim_live_condition()
        .add(Column::State.eq(FileVersionState::Superseded.as_str()))
        .add(Expr::exists(newer_version_query()))
        .add(Expr::not_exists(held))
        .add(Expr::not_exists(pins))
        .add(Expr::not_exists(version_findings_query()))
}

fn trim_live_condition() -> Condition {
    let mut condition = live_version_condition();
    for (kind, column) in [
        (ScopeKind::Tenant, Column::TenantId),
        (ScopeKind::Space, Column::SpaceId),
        (ScopeKind::File, Column::FileId),
    ] {
        condition = condition.add(scope_has_tombstone(kind, Expr::col((Entity, column))).not());
    }
    let record = Func::coalesce([
        Expr::col((Entity, Column::TaskId)),
        Expr::col((Entity, Column::GoalId)),
    ]);
    condition.add(scope_has_tombstone(ScopeKind::Record, record.into()).not())
}

fn newer_version_query() -> SelectStatement {
    let newer = Alias::new("newer");
    Query::select()
        .expr(Expr::val(1))
        .from_as(Entity, newer.clone())
        .and_where(
            Expr::col((newer.clone(), Column::FileId)).eq(Expr::col((Entity, Column::FileId))),
        )
        .and_where(
            Expr::col((newer.clone(), Column::VersionNumber))
                .gt(Expr::col((Entity, Column::VersionNumber))),
        )
        .and_where(Expr::col((newer.clone(), Column::CompletedAt)).is_not_null())
        .and_where(Expr::col((newer.clone(), Column::ErasedAt)).is_null())
        .and_where(scope_has_tombstone(ScopeKind::Version, Expr::col((newer, Column::Id))).not())
        .to_owned()
}

fn version_findings_query() -> SelectStatement {
    use crate::entity::{space_goal as goal, space_goal_finding as finding};
    Query::select()
        .expr(Expr::val(1))
        .from(finding::Entity)
        .inner_join(
            goal::Entity,
            Expr::col((goal::Entity, goal::Column::Id))
                .eq(Expr::col((finding::Entity, finding::Column::GoalId))),
        )
        .and_where(
            Expr::col((finding::Entity, finding::Column::TenantId))
                .eq(Expr::col((Entity, Column::TenantId))),
        )
        .and_where(
            Expr::col((finding::Entity, finding::Column::EvidenceVersionId))
                .eq(Expr::col((Entity, Column::Id))),
        )
        .to_owned()
}
