use std::collections::HashMap;

use chrono::{DateTime, FixedOffset};
use futures_util::TryStreamExt;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Func, OnConflict, SimpleExpr, UnionType};
use sea_orm::{
    ColumnTrait, Condition, ConnectionTrait, DbBackend, DbErr, EntityTrait, JoinType, QueryFilter,
    QuerySelect, QueryTrait, RelationTrait, Select, StreamTrait,
};
use uuid::Uuid;

use super::agent_file::{listed_file_condition, live_version_condition};
use super::knowledge::contains_pattern;
use super::{RESULT_BATCH, unique_uuids};
use crate::entity::{
    space_agent_file as file, space_agent_file_version as version, space_file_text as text,
};
use crate::search_text::fold_letters;

pub(crate) struct FileTextRepository<'a, C>(pub &'a C);

pub(crate) type TextHit = (Uuid, Uuid, i64, DateTime<FixedOffset>, Option<i64>);

impl<C: ConnectionTrait> FileTextRepository<'_, C> {
    pub(crate) async fn upsert(&self, row: text::ActiveModel) -> Result<(), DbErr> {
        text::Entity::insert(row)
            .on_conflict(
                OnConflict::column(text::Column::VersionId)
                    .update_columns([
                        text::Column::Text,
                        text::Column::TextFolded,
                        text::Column::LimitBytes,
                        text::Column::SearchedBytes,
                        text::Column::UpdatedAt,
                    ])
                    .to_owned(),
            )
            .exec_without_returning(self.0)
            .await?;
        Ok(())
    }

    pub(crate) async fn delete(&self, tenant: Uuid, ids: &[Uuid]) -> Result<(), DbErr> {
        for ids in ids.chunks(RESULT_BATCH) {
            text::Entity::delete_many()
                .filter(text::Column::TenantId.eq(tenant))
                .filter(text::Column::VersionId.is_in(ids.iter().copied()))
                .exec(self.0)
                .await?;
        }
        Ok(())
    }

    pub(crate) async fn limit(&self, id: Uuid) -> Result<Option<i64>, DbErr> {
        text::Entity::find_by_id(id)
            .select_only()
            .column(text::Column::LimitBytes)
            .into_tuple()
            .one(self.0)
            .await
    }

    pub(crate) async fn matching(
        &self,
        scope: (Uuid, Uuid),
        filter_files: Option<&[Uuid]>,
        words: &[String],
        limit: i64,
    ) -> Result<Vec<TextHit>, DbErr> {
        if words.is_empty() {
            return Ok(Vec::new());
        }
        let backend = self.0.get_database_backend();
        let Some(condition) = text_words_condition(backend, words) else {
            return Ok(Vec::new());
        };
        match filter_files {
            None => self.matching_query(scope, limit, condition, None).await,
            Some([]) => Ok(Vec::new()),
            Some(ids) => {
                let mut matches = Vec::new();
                for chunk in unique_uuids(ids).chunks(RESULT_BATCH) {
                    matches.extend(
                        self.matching_query(scope, limit, condition.clone(), Some(chunk))
                            .await?,
                    );
                }
                Ok(matches)
            }
        }
    }

    async fn matching_query(
        &self,
        scope: (Uuid, Uuid),
        limit: i64,
        condition: Condition,
        ids: Option<&[Uuid]>,
    ) -> Result<Vec<TextHit>, DbErr> {
        let mut query = scoped_text(scope, limit)
            .select_only()
            .columns([text::Column::VersionId, text::Column::FileId])
            .column(version::Column::VersionNumber)
            .column(version::Column::CompletedAt)
            .column(text::Column::SearchedBytes);
        if let Some(ids) = ids {
            query = query.filter(text::Column::FileId.is_in(ids.iter().copied()));
        }
        query
            .filter(condition)
            .into_tuple::<TextHit>()
            .all(self.0)
            .await
    }

    pub(crate) async fn snippets(
        &self,
        scope: (Uuid, Uuid),
        ids: &[Uuid],
        limit: i64,
        excerpt: impl Fn(&str) -> String,
    ) -> Result<HashMap<Uuid, String>, DbErr>
    where
        C: StreamTrait + Send,
    {
        let mut snippets = HashMap::new();
        for ids in unique_uuids(ids).chunks(RESULT_BATCH) {
            let mut rows = scoped_text(scope, limit)
                .select_only()
                .columns([text::Column::VersionId, text::Column::Text])
                .filter(text::Column::VersionId.is_in(ids.iter().copied()))
                .into_tuple::<(Uuid, String)>()
                .stream(self.0)
                .await?;
            while let Some((version, text)) = rows.try_next().await? {
                snippets.insert(version, excerpt(&text));
            }
        }
        Ok(snippets)
    }

    pub(crate) async fn cut_limits(
        &self,
        scope: (Uuid, Uuid),
        ids: &[Uuid],
        limit: i64,
    ) -> Result<HashMap<Uuid, i64>, DbErr> {
        let mut limits = HashMap::new();
        for ids in unique_uuids(ids).chunks(RESULT_BATCH) {
            limits.extend(
                scoped_text(scope, limit)
                    .select_only()
                    .columns([text::Column::VersionId, text::Column::SearchedBytes])
                    .filter(text::Column::VersionId.is_in(ids.iter().copied()))
                    .filter(text::Column::SearchedBytes.is_not_null())
                    .into_tuple::<(Uuid, i64)>()
                    .all(self.0)
                    .await?,
            );
        }
        Ok(limits)
    }
}

pub(super) fn stale_text(limit: i64) -> SimpleExpr {
    let versions = text::Entity::find()
        .select_only()
        .column(text::Column::VersionId);
    let mut smaller = versions
        .clone()
        .filter(text::Column::LimitBytes.lt(limit))
        .into_query();
    let larger = versions
        .filter(text::Column::LimitBytes.gt(limit))
        .into_query();
    // Separate ranges let the planner seek both sides without walking equal keys.
    smaller.union(UnionType::All, larger);
    version::Column::Id.in_subquery(smaller)
}

pub(super) fn searchable_text() -> SimpleExpr {
    // Only extracted byte-for-byte text has a line count without renderer verification.
    // A literal verification predicate lets SQLite use the partial pending index.
    version::Column::TextLines
        .is_not_null()
        .or(version::Column::TextVisibilityVerified
            .into_expr()
            .eq(Expr::Constant(true.into())))
}

fn text_words_condition(backend: DbBackend, words: &[String]) -> Option<Condition> {
    let mut all = Condition::all();
    for word in words {
        let folded = fold_letters(word);
        if folded.trim().is_empty() {
            return None;
        }
        let expr = if backend == DbBackend::Sqlite {
            Func::cust(Alias::new("instr"))
                .args([
                    Expr::col((text::Entity, text::Column::TextFolded)),
                    Expr::val(folded),
                ])
                .gt(0)
        } else {
            Expr::col((text::Entity, text::Column::TextFolded)).like(contains_pattern(&folded))
        };
        all = all.add(expr);
    }
    Some(all)
}

fn scoped_text((tenant, space): (Uuid, Uuid), limit: i64) -> Select<text::Entity> {
    let relation = text::Entity::belongs_to(version::Entity)
        .from((text::Column::TenantId, text::Column::VersionId))
        .to((version::Column::TenantId, version::Column::Id))
        .on_condition(|left, right| {
            Expr::col((left.clone(), text::Column::SpaceId))
                .equals((right.clone(), version::Column::SpaceId))
                .and(
                    Expr::col((left, text::Column::FileId))
                        .equals((right, version::Column::FileId)),
                )
                .into()
        })
        .into();
    text::Entity::find()
        .join(JoinType::InnerJoin, relation)
        .join(
            JoinType::InnerJoin,
            version::Relation::SpaceAgentFile1.def(),
        )
        .filter(text::Column::TenantId.eq(tenant))
        .filter(text::Column::SpaceId.eq(space))
        .filter(text::Column::LimitBytes.eq(limit))
        .filter(searchable_text())
        .filter(version::Column::TextIndexedAt.is_not_null())
        .filter(live_version_condition())
        .filter(listed_file_condition())
        .filter(file::Column::TenantId.eq(tenant))
        .filter(file::Column::SpaceId.eq(space))
        .filter(file::Column::TaskId.is_not_null())
}
