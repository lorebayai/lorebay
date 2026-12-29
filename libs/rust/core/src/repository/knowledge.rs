use std::collections::{BTreeSet, HashMap, HashSet};

use sea_orm::sea_query::{
    Alias, BinOper, ColumnRef, Expr, ExprTrait, Func, IntoColumnRef, JoinType, LikeExpr, LockType,
    OnConflict, Order, Query, SelectStatement, SimpleExpr,
};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, ConnectionTrait, DbBackend, DbErr, DeriveIden,
    EntityTrait, FromQueryResult, QueryFilter, QueryOrder, QuerySelect, RelationTrait, Set,
    TryIntoModel,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::SearchNameRepository;
use crate::domain::key::ItemRef;
use crate::domain::stored::{stored_id, stored_time};
use crate::entity::space;
use crate::entity::space_knowledge::{ActiveModel, Column, Entity, Model, Relation};
use crate::entity::space_knowledge_version::{Column as VersionColumn, Entity as VersionEntity};
use crate::search_text::folded_knowledge_words;
use crate::{KnowledgeTarget, fold_letters, folded_words};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgeRepository<'a, C> {
    pub connection: &'a C,
}

#[derive(Clone, Debug, FromQueryResult, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgeListRow {
    pub id: Uuid,
    pub number: i64,
    pub link_token: String,
    pub path: String,
    pub display_name: Option<String>,
    pub derived_display_name: Option<String>,
    pub summary: String,
    /// The text in force, read for a keyword's matches alone.
    pub content: Option<String>,
    pub position: String,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgeListRequest<'a> {
    pub tenant: &'a str,
    pub space: &'a str,
    pub prefix: Option<&'a str>,
    pub keyword: Option<&'a str>,
    pub after: Option<&'a str>,
    pub limit: u64,
}

#[derive(Clone, Debug, FromQueryResult, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgeRuleRow {
    pub id: Uuid,
    pub number: i64,
    pub link_token: String,
    pub path: String,
    pub display_name: Option<String>,
    pub derived_display_name: Option<String>,
    pub position: String,
    pub characters: i64,
}

#[derive(Clone, Debug, FromQueryResult, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgeFullRuleRow {
    pub id: Uuid,
    pub number: i64,
    pub link_token: String,
    pub path: String,
    pub display_name: Option<String>,
    pub derived_display_name: Option<String>,
    pub summary: String,
    pub content: String,
}

#[derive(Clone, Debug, FromQueryResult, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgeMapRow {
    pub path: String,
    pub display_name: Option<String>,
    pub derived_display_name: Option<String>,
    pub rule: bool,
    pub summary: String,
}

#[derive(Clone, Debug, FromQueryResult, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PublishedFolderEntryRow {
    pub id: Uuid,
    pub path: String,
    pub path_key: String,
    pub display_name: Option<String>,
    pub derived_display_name: Option<String>,
}

impl<C: ConnectionTrait> KnowledgeRepository<'_, C> {
    pub async fn by_ids(&self, ids: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::Id.is_in(ids.iter().copied()))
            .all(self.connection)
            .await
    }

    pub async fn by_link_token(&self, token: &str) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::LinkToken.eq(token))
            .one(self.connection)
            .await
    }

    pub async fn by_link_tokens(&self, tokens: &[String]) -> Result<Vec<Model>, DbErr> {
        let mut rows = Vec::new();
        for chunk in tokens.chunks(super::RESULT_BATCH) {
            rows.extend(
                Entity::find()
                    .filter(Column::LinkToken.is_in(chunk.iter().cloned()))
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(rows)
    }

    pub async fn live_in_space(
        &self,
        tenant_id: Uuid,
        space_id: Uuid,
    ) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::TenantId.eq(tenant_id))
            .filter(Column::SpaceId.eq(space_id))
            .filter(Column::LatestVersion.is_not_null())
            .filter(Column::DeletedAt.is_null())
            .order_by_asc(Column::PathKey)
            .order_by_asc(Column::Id)
            .all(self.connection)
            .await
    }

    /// Returns `(space_id, path_key)` for every entry occupying a path (live, removed, or proposed).
    pub async fn occupied_path_keys_in_spaces(
        &self,
        tenant_id: Uuid,
        space_ids: &[Uuid],
    ) -> Result<Vec<(Uuid, String)>, DbErr> {
        let mut rows = Vec::new();
        for chunk in super::unique_uuids(space_ids).chunks(super::RESULT_BATCH) {
            rows.extend(
                Entity::find()
                    .select_only()
                    .column(Column::SpaceId)
                    .column(Column::PathKey)
                    .filter(Column::TenantId.eq(tenant_id))
                    .filter(Column::SpaceId.is_in(chunk.iter().copied()))
                    .filter(Column::PathKey.is_not_null())
                    .into_tuple::<(Uuid, String)>()
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(rows)
    }

    pub async fn by_path_keys(&self, space: &str, keys: &[String]) -> Result<Vec<Model>, DbErr> {
        if keys.is_empty() {
            return Ok(Vec::new());
        }
        Entity::find()
            .filter(Column::SpaceId.eq(stored_id(space)))
            .filter(Column::PathKey.is_in(keys))
            .all(self.connection)
            .await
    }

    /// Returns entries in `space_id` matching any of the given entry `numbers`.
    pub async fn by_numbers_in_space(
        &self,
        tenant_id: Uuid,
        space_id: Uuid,
        numbers: &[i64],
    ) -> Result<Vec<Model>, DbErr> {
        if numbers.is_empty() {
            return Ok(Vec::new());
        }
        Entity::find()
            .filter(Column::TenantId.eq(tenant_id))
            .filter(Column::SpaceId.eq(space_id))
            .filter(Column::Number.is_in(numbers.iter().copied()))
            .all(self.connection)
            .await
    }

    /// Returns `(path_key, model)` pairs for historical paths occupied by prior versions in `space_id`.
    pub async fn left_paths_in_space_for_keys(
        &self,
        tenant_id: Uuid,
        space_id: Uuid,
        keys: &[String],
    ) -> Result<Vec<(String, Model)>, DbErr> {
        if keys.is_empty() {
            return Ok(Vec::new());
        }
        let rows = Entity::find()
            .select_only()
            .column(VersionColumn::PathKey)
            .column(Column::Id)
            .join(JoinType::InnerJoin, Relation::SpaceKnowledgeVersion.def())
            .filter(Column::SpaceId.eq(space_id))
            .filter(VersionColumn::TenantId.eq(tenant_id))
            .filter(VersionColumn::PathKey.is_in(keys))
            .order_by_desc(VersionColumn::CreatedAt)
            .order_by_desc(VersionColumn::Id)
            .into_tuple::<(String, Uuid)>()
            .all(self.connection)
            .await?;
        let mut seen = HashSet::new();
        let mut chosen = Vec::new();
        for (key, id) in rows {
            if seen.insert(key.clone()) {
                chosen.push((key, id));
            }
        }
        let ids: Vec<Uuid> = chosen.iter().map(|(_, id)| *id).collect();
        let entries: HashMap<Uuid, Model> = if ids.is_empty() {
            HashMap::new()
        } else {
            self.by_ids(&ids)
                .await?
                .into_iter()
                .map(|row| (row.id, row))
                .collect()
        };
        Ok(chosen
            .into_iter()
            .filter_map(|(key, id)| Some((key, entries.get(&id)?.clone())))
            .collect())
    }

    pub async fn rules(
        &self,
        space: &str,
        after: Option<&str>,
        limit: u64,
    ) -> Result<Vec<KnowledgeRuleRow>, DbErr> {
        let backend = self.connection.get_database_backend();
        let position = collated(backend, Expr::col((Entity, Column::PathKey)));
        let characters = Func::cust(Alias::new("length"))
            .arg(Expr::col((VersionEntity, VersionColumn::Content)))
            .cast_as(Alias::new("bigint"));
        let mut query = latest_rows(space);
        query
            .and_where(Expr::col((Entity, Column::Rule)).eq(true))
            .expr_as(position.clone(), "position")
            .expr_as(characters, "characters")
            .order_by_expr(position.clone(), Order::Asc)
            .limit(limit);
        if let Some(after) = after {
            query.and_where(position.gt(after));
        }
        self.connection
            .query_all(&query)
            .await?
            .iter()
            .map(|row| KnowledgeRuleRow::from_query_result(row, ""))
            .collect()
    }

    pub async fn rules_full(&self, space: &str) -> Result<Vec<KnowledgeFullRuleRow>, DbErr> {
        let backend = self.connection.get_database_backend();
        let position = collated(backend, Expr::col((Entity, Column::PathKey)));
        let mut query = latest_rows(space);
        query
            .and_where(Expr::col((Entity, Column::Rule)).eq(true))
            .columns([
                (VersionEntity, VersionColumn::Summary),
                (VersionEntity, VersionColumn::Content),
            ])
            .order_by_expr(position, Order::Asc);
        self.connection
            .query_all(&query)
            .await?
            .iter()
            .map(|row| KnowledgeFullRuleRow::from_query_result(row, ""))
            .collect()
    }

    pub async fn map_entries(&self, space: &str) -> Result<Vec<KnowledgeMapRow>, DbErr> {
        let backend = self.connection.get_database_backend();
        let position = collated(backend, Expr::col((Entity, Column::PathKey)));
        let mut query = latest_rows(space);
        query
            .column((Entity, Column::Rule))
            .column((VersionEntity, VersionColumn::Summary))
            .order_by_expr(position, Order::Asc);
        self.connection
            .query_all(&query)
            .await?
            .iter()
            .map(|row| KnowledgeMapRow::from_query_result(row, ""))
            .collect()
    }

    pub async fn rules_usage(&self, space: &str) -> Result<(u64, u64), DbErr> {
        let characters = Func::cust(Alias::new("length"))
            .arg(Expr::col((VersionEntity, VersionColumn::Content)));
        let row = Entity::find()
            .select_only()
            .expr_as(Func::count(Expr::col((Entity, Column::Id))), "count")
            .expr_as(Func::sum(characters), "characters")
            .join(JoinType::InnerJoin, Relation::SpaceKnowledgeVersion.def())
            .filter(
                Expr::col((Entity, Column::LatestVersion))
                    .eq(Expr::col((VersionEntity, VersionColumn::Version))),
            )
            .filter(Column::SpaceId.eq(stored_id(space)))
            .filter(Column::DeletedAt.is_null())
            .filter(Column::Rule.eq(true))
            .into_tuple::<(i64, Option<i64>)>()
            .one(self.connection)
            .await?
            .ok_or_else(|| DbErr::Type("Rules aggregate is missing".into()))?;
        Ok((
            u64::try_from(row.0).map_err(|error| DbErr::Type(error.to_string()))?,
            u64::try_from(row.1.unwrap_or(0)).map_err(|error| DbErr::Type(error.to_string()))?,
        ))
    }

    pub async fn release_unpublished(&self, ids: &[Uuid], at: i64) -> Result<(), DbErr> {
        if ids.is_empty() {
            return Ok(());
        }
        let mut query = Entity::find()
            .filter(Column::Id.is_in(ids.iter().copied()))
            .filter(Column::LatestVersion.is_null())
            .order_by_asc(Column::Id);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock(LockType::NoKeyUpdate);
        }
        let rows = query.all(self.connection).await?;
        if rows.is_empty() {
            return Ok(());
        }
        let at = stored_time(at)?;
        Entity::update_many()
            .col_expr(Column::PathKey, Expr::value(Option::<String>::None))
            .col_expr(Column::DeletedAt, Expr::value(Some(at)))
            .col_expr(Column::UpdatedAt, Expr::value(at))
            .filter(Column::Id.is_in(rows.into_iter().map(|row| row.id)))
            .filter(Column::LatestVersion.is_null())
            .exec(self.connection)
            .await?;
        Ok(())
    }

    /// Locks the published entries the targets name and the `also` entries, in ascending ID order.
    pub async fn lock_targets(
        &self,
        space: &str,
        targets: &[&KnowledgeTarget],
        also: &BTreeSet<Uuid>,
    ) -> Result<Vec<Model>, DbErr> {
        let mut names = BTreeSet::new();
        let mut ids = BTreeSet::new();
        let mut numbers = BTreeSet::new();
        for target in targets {
            if let Some(path) = &target.path {
                names.insert(path.to_lowercase());
            } else if let Some(item) = target.item() {
                match item {
                    ItemRef::Id(id) => {
                        ids.extend(stored_id(id));
                    }
                    ItemRef::Key(number) => {
                        numbers.insert(number);
                    }
                }
            }
        }
        let mut query = Entity::find()
            .filter(Column::SpaceId.eq(stored_id(space)))
            .filter(
                Condition::any()
                    .add(
                        Condition::all()
                            .add(Column::LatestVersion.is_not_null())
                            .add(
                                Condition::any()
                                    .add(Column::PathKey.is_in(names))
                                    .add(Column::Id.is_in(ids))
                                    .add(Column::Number.is_in(numbers)),
                            ),
                    )
                    .add(Column::Id.is_in(also.iter().copied())),
            )
            .order_by_asc(Column::Id);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock(LockType::NoKeyUpdate);
        }
        query.all(self.connection).await
    }

    /// Locks these entries in ascending ID order.
    pub async fn lock_ids(&self, ids: &BTreeSet<Uuid>) -> Result<(), DbErr> {
        if ids.is_empty() || self.connection.get_database_backend() != DbBackend::Postgres {
            return Ok(());
        }
        Entity::find()
            .filter(Column::Id.is_in(ids.iter().copied()))
            .order_by_asc(Column::Id)
            .lock_exclusive()
            .all(self.connection)
            .await?;
        Ok(())
    }

    /// Locks and returns the specified space entries in ascending ID order using `NO KEY UPDATE`.
    pub async fn lock_space_ids(
        &self,
        tenant_id: Uuid,
        space_id: Uuid,
        ids: &BTreeSet<Uuid>,
    ) -> Result<Vec<Model>, DbErr> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let mut query = Entity::find()
            .filter(Column::TenantId.eq(tenant_id))
            .filter(Column::SpaceId.eq(space_id))
            .filter(Column::Id.is_in(ids.iter().copied()))
            .order_by_asc(Column::Id);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock(LockType::NoKeyUpdate);
        }
        query.all(self.connection).await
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

    pub async fn lock_key_share_by_id(
        &self,
        tenant_id: Uuid,
        id: Uuid,
    ) -> Result<Option<Model>, DbErr> {
        let mut query = Entity::find_by_id(id).filter(Column::TenantId.eq(tenant_id));
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock(LockType::KeyShare);
        }
        query.one(self.connection).await
    }

    /// Locks the entries' keys in ID order, and returns how many exist.
    pub async fn lock_key_share_ids(&self, tenant_id: Uuid, ids: &[Uuid]) -> Result<usize, DbErr> {
        let mut query = Entity::find()
            .filter(Column::TenantId.eq(tenant_id))
            .filter(Column::Id.is_in(ids.iter().copied()))
            .order_by_asc(Column::Id);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock(LockType::KeyShare);
        }
        Ok(query.all(self.connection).await?.len())
    }

    pub async fn path_conflicts(&self, space: &str, path: &str) -> Result<Vec<Model>, DbErr> {
        let mut parents = Vec::new();
        for (index, _) in path.match_indices('/') {
            parents.push(path[..index].to_owned());
        }
        parents.push(path.to_owned());
        let path_key = collated(
            self.connection.get_database_backend(),
            Expr::col((Entity, Column::PathKey)),
        );
        Entity::find()
            .filter(Column::SpaceId.eq(stored_id(space)))
            .filter(
                Condition::any().add(Column::PathKey.is_in(parents)).add(
                    Condition::all()
                        .add(path_key.clone().gte(format!("{path}/")))
                        .add(path_key.lt(format!("{path}0"))),
                ),
            )
            .all(self.connection)
            .await
    }

    pub async fn target(
        &self,
        space: &str,
        target: &KnowledgeTarget,
        lock: bool,
    ) -> Result<Option<Model>, DbErr> {
        let condition = if let Some(path) = &target.path {
            Some(Column::PathKey.eq(path.to_lowercase()))
        } else {
            target
                .item()
                .and_then(|item| item.condition(Column::Number, Column::Id))
        };
        match condition {
            Some(condition) => self.target_row(space, condition, lock).await,
            None => Ok(None),
        }
    }

    pub async fn left_path(
        &self,
        tenant: &str,
        space: &str,
        path: &str,
    ) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .join(JoinType::InnerJoin, Relation::SpaceKnowledgeVersion.def())
            .filter(Column::SpaceId.eq(stored_id(space)))
            .filter(VersionColumn::TenantId.eq(stored_id(tenant)))
            .filter(VersionColumn::PathKey.eq(path.to_lowercase()))
            .order_by_desc(VersionColumn::CreatedAt)
            .order_by_desc(VersionColumn::Id)
            .one(self.connection)
            .await
    }

    async fn target_row(
        &self,
        space: &str,
        condition: SimpleExpr,
        lock: bool,
    ) -> Result<Option<Model>, DbErr> {
        let mut query = Entity::find()
            .filter(Column::SpaceId.eq(stored_id(space)))
            .filter(condition);
        if lock && self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock_exclusive();
        }
        query.one(self.connection).await
    }

    /// Sets the folded summary and body of the version in force; `None` for a deletion.
    pub async fn set_text_folded(&self, id: Uuid, text: Option<String>) -> Result<(), DbErr> {
        Entity::update_many()
            .col_expr(Column::TextFolded, Expr::value(text))
            .filter(Column::Id.eq(id))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn insert(&self, model: ActiveModel) -> Result<u64, DbErr> {
        let row = model.clone().try_into_model()?;
        let inserted = Entity::insert(model)
            .on_conflict(
                OnConflict::columns([Column::SpaceId, Column::PathKey])
                    .do_nothing()
                    .to_owned(),
            )
            .exec_without_returning(self.connection)
            .await?;
        if inserted > 0 {
            SearchNameRepository(self.connection)
                .set_or_remove(&row)
                .await?;
        }
        Ok(inserted)
    }

    pub async fn update(&self, mut model: ActiveModel) -> Result<Model, DbErr> {
        if (model.path.is_set() || model.display_name.is_set())
            && let Some(path) = model.path.try_as_ref()
        {
            let display_name = model.display_name.try_as_ref().and_then(Option::as_deref);
            model.name_folded = Set(folded_entry_name(path, display_name));
        }
        let row = model.update(self.connection).await?;
        SearchNameRepository(self.connection)
            .set_or_remove(&row)
            .await?;
        Ok(row)
    }

    pub async fn list(
        &self,
        request: KnowledgeListRequest<'_>,
    ) -> Result<Vec<KnowledgeListRow>, DbErr> {
        let backend = self.connection.get_database_backend();
        let mut query = latest_rows(request.space);
        query.and_where(Expr::col((Entity, Column::TenantId)).eq(stored_id(request.tenant)));
        let position = if let Some(keyword) = request.keyword {
            search_page(&mut query, backend, &request, keyword)
        } else {
            query.join_subquery(
                JoinType::InnerJoin,
                grouped_page(backend, &request),
                KnowledgePage::Table,
                Expr::col((Entity, Column::Number))
                    .eq(Expr::col((KnowledgePage::Table, KnowledgePage::Number))),
            );
            query.expr_as(Expr::value(None::<String>), KnowledgePage::Content);
            Expr::col((KnowledgePage::Table, KnowledgePage::Position))
        };
        query
            .column((VersionEntity, VersionColumn::Summary))
            .expr_as(position.clone(), KnowledgePage::Position)
            .order_by_expr(collated(backend, position), Order::Asc)
            .limit(request.limit);
        self.connection
            .query_all(&query)
            .await?
            .iter()
            .map(|row| KnowledgeListRow::from_query_result(row, ""))
            .collect()
    }

    /// Counts published non-deleted Knowledge entries per space.
    pub async fn count_by_spaces(&self, spaces: &[Uuid]) -> Result<HashMap<Uuid, u64>, DbErr> {
        super::count_by_space(
            self.connection,
            Entity::find()
                .filter(Column::LatestVersion.is_not_null())
                .filter(Column::DeletedAt.is_null()),
            Column::SpaceId,
            Column::Id,
            spaces,
        )
        .await
    }

    /// The space of an entry in the given tenant; `None` for a malformed ID or an entry in another tenant.
    pub async fn space_of(
        &self,
        tenant: &str,
        id: &str,
        published: bool,
    ) -> Result<Option<Uuid>, DbErr> {
        self.entry_space(tenant, id, published.then_some(false))
            .await
    }

    pub async fn space_of_published(&self, tenant: &str, id: &str) -> Result<Option<Uuid>, DbErr> {
        self.entry_space(tenant, id, Some(true)).await
    }

    async fn entry_space(
        &self,
        tenant: &str,
        id: &str,
        include_removed: Option<bool>,
    ) -> Result<Option<Uuid>, DbErr> {
        let (Some(tenant), Some(id)) = (stored_id(tenant), stored_id(id)) else {
            return Ok(None);
        };
        let mut query = Entity::find_by_id(id)
            .select_only()
            .column(Column::SpaceId)
            .join(JoinType::InnerJoin, Relation::Space.def())
            .filter(space::Column::TenantId.eq(tenant));
        if let Some(include_removed) = include_removed {
            query = query.filter(Column::LatestVersion.is_not_null());
            if !include_removed {
                query = query.filter(Column::DeletedAt.is_null());
            }
        }
        query.into_tuple::<Uuid>().one(self.connection).await
    }

    pub async fn published_in_folders(
        &self,
        space: Uuid,
        folders: &[String],
    ) -> Result<Vec<PublishedFolderEntryRow>, DbErr> {
        if folders.is_empty() {
            return Ok(Vec::new());
        }
        let backend = self.connection.get_database_backend();
        let folder_condition = folders.iter().fold(Condition::any(), |cond, folder| {
            cond.add(folder_match(backend, folder))
        });
        let position = collated(backend, Expr::col((Entity, Column::PathKey)));
        let mut query = Query::select();
        query
            .columns([
                Column::Id,
                Column::Path,
                Column::PathKey,
                Column::DisplayName,
                Column::DerivedDisplayName,
            ])
            .from(Entity)
            .and_where(Expr::col((Entity, Column::SpaceId)).eq(space))
            .and_where(Expr::col((Entity, Column::LatestVersion)).is_not_null())
            .and_where(Expr::col((Entity, Column::DeletedAt)).is_null())
            .and_where(Expr::col((Entity, Column::PathKey)).is_not_null())
            .cond_where(folder_condition)
            .order_by_expr(position, Order::Asc);
        self.connection
            .query_all(&query)
            .await?
            .iter()
            .map(|row| PublishedFolderEntryRow::from_query_result(row, ""))
            .collect()
    }
}

/// The stored form a keyword matches an entry's path and title in.
pub(crate) fn folded_entry_name(path: &str, display_name: Option<&str>) -> String {
    fold_letters(&format!("{path}\n{}", display_name.unwrap_or_default()))
}

/// Matches columns that store folded text; text that folds to nothing or only spaces matches nothing.
pub(crate) fn folded_condition(
    backend: DbBackend,
    text: &str,
    columns: impl IntoIterator<Item = ColumnRef>,
) -> Condition {
    let folded = fold_letters(text);
    if folded.trim().is_empty() {
        return Condition::all().add(Expr::val(false));
    }
    let pattern = contains_pattern(&folded);
    columns
        .into_iter()
        .fold(Condition::any(), |condition, column| {
            condition.add(collated(backend, Expr::col(column)).like(pattern.clone()))
        })
}

/// Matches a folded column that holds every word of `text`, in any order; no words match nothing.
pub(crate) fn folded_words_condition(
    backend: DbBackend,
    text: &str,
    column: impl IntoColumnRef,
) -> Condition {
    let column = column.into_column_ref();
    let words = folded_words(text);
    if words.is_empty() {
        return Condition::all().add(Expr::val(false));
    }
    words.iter().fold(Condition::all(), |condition, word| {
        condition.add(folded_condition(backend, word, [column.clone()]))
    })
}

fn contains_pattern(text: &str) -> LikeExpr {
    let escaped = text
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    LikeExpr::new(format!("%{escaped}%")).escape('\\')
}

fn folder_match(backend: DbBackend, folder: &str) -> Condition {
    if folder.is_empty() {
        return Condition::all()
            .add(Expr::col((Entity, Column::PathKey)).not_like(LikeExpr::new("%/%")));
    }
    let escaped = folder
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    let path_key = collated(backend, Expr::col((Entity, Column::PathKey)));
    Condition::all()
        .add(path_key.clone().gte(format!("{folder}/")))
        .add(path_key.lt(format!("{folder}0")))
        .add(
            Expr::col((Entity, Column::PathKey))
                .not_like(LikeExpr::new(format!("{escaped}/%/%")).escape('\\')),
        )
}

#[derive(DeriveIden)]
enum KnowledgePage {
    Content,
    Number,
    Position,
    Table,
}

fn latest_rows(space: &str) -> SelectStatement {
    Query::select()
        .columns(
            [
                Column::Id,
                Column::Number,
                Column::LinkToken,
                Column::Path,
                Column::DisplayName,
                Column::DerivedDisplayName,
            ]
            .map(|column| (Entity, column)),
        )
        .from(Entity)
        .join(
            JoinType::InnerJoin,
            VersionEntity,
            Condition::all()
                .add(
                    Expr::col((Entity, Column::Id))
                        .eq(Expr::col((VersionEntity, VersionColumn::KnowledgeId))),
                )
                .add(
                    Expr::col((Entity, Column::LatestVersion))
                        .eq(Expr::col((VersionEntity, VersionColumn::Version))),
                ),
        )
        .and_where(Expr::col((Entity, Column::SpaceId)).eq(stored_id(space)))
        .and_where(Expr::col((Entity, Column::LatestVersion)).is_not_null())
        .and_where(Expr::col((Entity, Column::DeletedAt)).is_null())
        .to_owned()
}

fn grouped_page(backend: DbBackend, request: &KnowledgeListRequest<'_>) -> SelectStatement {
    let position = collated(backend, level_position(backend, request.prefix));
    let mut query = Query::select();
    query
        .from(Entity)
        .expr_as(position.clone(), KnowledgePage::Position)
        .expr_as(
            Func::min(Expr::col((Entity, Column::Number))),
            KnowledgePage::Number,
        )
        .and_where(Expr::col((Entity, Column::SpaceId)).eq(stored_id(request.space)))
        .and_where(Expr::col((Entity, Column::LatestVersion)).is_not_null())
        .and_where(Expr::col((Entity, Column::DeletedAt)).is_null());
    filter_page(&mut query, backend, request);
    // Postgres compares parameter identities in grouping expressions, so reuse the selected alias.
    query
        .group_by_col(KnowledgePage::Position)
        .order_by_expr(Expr::col(KnowledgePage::Position), Order::Asc)
        .limit(request.limit)
        .to_owned()
}

fn filter_page(
    query: &mut SelectStatement,
    backend: DbBackend,
    request: &KnowledgeListRequest<'_>,
) {
    let path = collated(backend, Expr::col((Entity, Column::PathKey)));
    if let Some(prefix) = request.prefix {
        query
            .and_where(path.clone().gte(format!("{prefix}/")))
            .and_where(path.clone().lt(format!("{prefix}0")));
    }
    if let Some(after) = request.after {
        let condition = if let Some(prefix) = after.strip_suffix('/') {
            path.gte(format!("{prefix}0"))
        } else {
            path.gt(after)
        };
        query.and_where(condition);
    }
}

fn level_position(backend: DbBackend, prefix: Option<&str>) -> Expr {
    let leading = prefix.map_or(0, |prefix| prefix.chars().count() + 1) as i32;
    let path = Expr::col((Entity, Column::PathKey));
    let rest: Expr = Func::cust(Alias::new("substr"))
        .args([path.clone(), Expr::value(leading + 1)])
        .into();
    let function = string_position(backend);
    let slash: Expr = Func::cust(Alias::new(function))
        .args([rest, Expr::value("/")])
        .into();
    let directory = Func::cust(Alias::new("substr")).args([
        path.clone(),
        Expr::value(1),
        Expr::value(leading).add(slash.clone()),
    ]);
    Expr::case(slash.gt(0), directory).finally(path).into()
}

/// Keeps the entries holding every word of `keyword` and returns their ranked position.
fn search_page(
    query: &mut SelectStatement,
    backend: DbBackend,
    request: &KnowledgeListRequest<'_>,
    keyword: &str,
) -> Expr {
    let mut words = folded_knowledge_words(keyword);
    words.sort_unstable();
    words.dedup();
    let position = ranked_position(backend, &words);
    filter_page(
        query,
        backend,
        &KnowledgeListRequest {
            after: None,
            ..request.clone()
        },
    );
    query
        .cond_where(words_match(backend, &words))
        .column((VersionEntity, VersionColumn::Content));
    if let Some(after) = request.after {
        query.and_where(collated(backend, position.clone()).gt(after));
    }
    position
}

const KNOWLEDGE_SINGLE_QUOTES: [&str; 5] =
    ["\u{2018}", "\u{2019}", "\u{201A}", "\u{201B}", "\u{05F3}"];
const KNOWLEDGE_DOUBLE_QUOTES: [&str; 5] =
    ["\u{201C}", "\u{201D}", "\u{201E}", "\u{201F}", "\u{05F4}"];

// Stored Knowledge rows keep original quotation marks, so normalize only when a term has quotes.
fn quote_folded(mut expression: Expr, word: &str) -> Expr {
    for (target, marks) in [
        ("'", KNOWLEDGE_SINGLE_QUOTES),
        ("\"", KNOWLEDGE_DOUBLE_QUOTES),
    ] {
        if word.contains(target) {
            for mark in marks {
                expression = Func::cust(Alias::new("replace"))
                    .args([expression, Expr::value(mark), Expr::value(target)])
                    .into();
            }
        }
    }
    expression
}

fn knowledge_term_condition(
    backend: DbBackend,
    word: &str,
    columns: impl IntoIterator<Item = ColumnRef>,
) -> Condition {
    if word.trim().is_empty() {
        return Condition::all().add(Expr::val(false));
    }
    let pattern = contains_pattern(word);
    columns
        .into_iter()
        .fold(Condition::any(), |condition, column| {
            let expression = quote_folded(Expr::col(column), word);
            condition.add(collated(backend, expression).like(pattern.clone()))
        })
}

fn words_match(backend: DbBackend, words: &[String]) -> Condition {
    if words.is_empty() {
        return Condition::all().add(Expr::val(false));
    }
    words.iter().fold(Condition::all(), |condition, word| {
        let columns = [
            (Entity, Column::NameFolded).into_column_ref(),
            (Entity, Column::TextFolded).into_column_ref(),
        ];
        condition.add(knowledge_term_condition(backend, word, columns))
    })
}

/// A word in the path, title or first summary line puts an entry above one matching in its body.
fn ranked_position(backend: DbBackend, words: &[String]) -> Expr {
    let text = Expr::col((Entity, Column::TextFolded));
    let function = string_position(backend);
    let ended = text
        .clone()
        .binary(BinOper::Custom("||"), Expr::value("\n"));
    let line_end: Expr = Func::cust(Alias::new(function))
        .args([ended, Expr::value("\n")])
        .into();
    let first_line: Expr = Func::cust(Alias::new("substr"))
        .args([text, Expr::value(1), line_end.sub(1)])
        .into();
    let near = words
        .iter()
        .fold(Condition::any().add(Expr::val(false)), |condition, word| {
            let line = collated(backend, quote_folded(first_line.clone(), word))
                .like(contains_pattern(word));
            let name = knowledge_term_condition(
                backend,
                word,
                [(Entity, Column::NameFolded).into_column_ref()],
            );
            condition.add(name).add(line)
        });
    let rank: Expr = Expr::case(near, "0").finally("1").into();
    rank.binary(BinOper::Custom("||"), Expr::col((Entity, Column::PathKey)))
}

fn string_position(backend: DbBackend) -> &'static str {
    if backend == DbBackend::Postgres {
        "strpos"
    } else {
        "instr"
    }
}

#[expect(
    clippy::disallowed_methods,
    reason = "sea-query has no expression-level collation builder"
)]
pub(crate) fn collated(backend: DbBackend, expression: Expr) -> Expr {
    if backend == DbBackend::Postgres {
        Expr::cust_with_expr("$1 COLLATE \"C\"", expression)
    } else {
        expression
    }
}
