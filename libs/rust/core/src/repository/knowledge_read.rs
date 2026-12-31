use std::collections::{HashMap, HashSet};

use chrono::NaiveDate;
use sea_orm::sea_query::{Expr, ExprTrait, OnConflict};
use sea_orm::{
    ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QueryOrder, QuerySelect,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::space_knowledge_read as read;

/// Aggregated agent read counts for one entry inside the configured reads window.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentReadCounts {
    pub reads: u64,
    pub tasks: u64,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgeReadRepository<'a, C> {
    pub connection: &'a C,
}

/// Identifying key for one `(day, reader_id, task_key)` read record lookup.
#[derive(Clone, Copy, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ReadKey {
    pub day: NaiveDate,
    pub reader_id: Uuid,
    pub task_key: Uuid,
}

impl<C: ConnectionTrait> KnowledgeReadRepository<'_, C> {
    pub async fn agent_daily_reads_in_space(
        &self,
        tenant_id: Uuid,
        space_id: Uuid,
        cutoff_day: NaiveDate,
    ) -> Result<Vec<(Uuid, NaiveDate, u64)>, DbErr> {
        let rows = read::Entity::find()
            .select_only()
            .column(read::Column::KnowledgeId)
            .column(read::Column::Day)
            .column_as(Expr::col(read::Column::KnowledgeId).count(), "reads")
            .filter(read::Column::TenantId.eq(tenant_id))
            .filter(read::Column::SpaceId.eq(space_id))
            .filter(read::Column::ByAgent.eq(true))
            .filter(read::Column::Day.gte(cutoff_day))
            .group_by(read::Column::KnowledgeId)
            .group_by(read::Column::Day)
            .order_by_asc(read::Column::Day)
            .into_tuple::<(Uuid, NaiveDate, i64)>()
            .all(self.connection)
            .await?;
        Ok(rows
            .into_iter()
            .map(|(id, day, reads)| (id, day, u64::try_from(reads).unwrap_or(0)))
            .collect())
    }

    /// Returns the subset of `entry_ids` that already have a read row for `key`.
    pub async fn existing_today(
        &self,
        tenant_id: Uuid,
        entry_ids: &[Uuid],
        key: ReadKey,
    ) -> Result<HashSet<Uuid>, DbErr> {
        let mut found = HashSet::new();
        for chunk in super::unique_uuids(entry_ids).chunks(super::RESULT_BATCH) {
            let rows = read::Entity::find()
                .select_only()
                .column(read::Column::KnowledgeId)
                .filter(read::Column::TenantId.eq(tenant_id))
                .filter(read::Column::KnowledgeId.is_in(chunk.iter().copied()))
                .filter(read::Column::Day.eq(key.day))
                .filter(read::Column::ReaderId.eq(key.reader_id))
                .filter(read::Column::TaskKey.eq(key.task_key))
                .into_tuple::<Uuid>()
                .all(self.connection)
                .await?;
            found.extend(rows);
        }
        Ok(found)
    }

    pub async fn insert_ignore_many(&self, models: Vec<read::ActiveModel>) -> Result<(), DbErr> {
        if models.is_empty() {
            return Ok(());
        }
        read::Entity::insert_many(models)
            .on_conflict(
                OnConflict::columns([
                    read::Column::TenantId,
                    read::Column::KnowledgeId,
                    read::Column::Day,
                    read::Column::ReaderId,
                    read::Column::TaskKey,
                ])
                .do_nothing()
                .to_owned(),
            )
            .exec_without_returning(self.connection)
            .await?;
        Ok(())
    }

    /// Returns entry IDs that have any read (person or agent) on or after `cutoff_day`.
    pub async fn read_since(
        &self,
        tenant_id: Uuid,
        entry_ids: &[Uuid],
        cutoff_day: NaiveDate,
    ) -> Result<HashSet<Uuid>, DbErr> {
        let mut found = HashSet::new();
        for chunk in super::unique_uuids(entry_ids).chunks(super::RESULT_BATCH) {
            let rows = read::Entity::find()
                .select_only()
                .column(read::Column::KnowledgeId)
                .distinct()
                .filter(read::Column::TenantId.eq(tenant_id))
                .filter(read::Column::KnowledgeId.is_in(chunk.iter().copied()))
                .filter(read::Column::Day.gte(cutoff_day))
                .into_tuple::<Uuid>()
                .all(self.connection)
                .await?;
            found.extend(rows);
        }
        Ok(found)
    }

    /// Returns per-entry agent read rows and distinct non-nil task keys on or after `cutoff_day`.
    pub async fn agent_reads_since(
        &self,
        tenant_id: Uuid,
        entry_ids: &[Uuid],
        cutoff_day: NaiveDate,
    ) -> Result<HashMap<Uuid, AgentReadCounts>, DbErr> {
        let nil = Uuid::nil();
        let mut counts = HashMap::new();
        for chunk in super::unique_uuids(entry_ids).chunks(super::RESULT_BATCH) {
            let task_expr = Expr::case(
                Expr::col(read::Column::TaskKey).ne(nil),
                Expr::col(read::Column::TaskKey),
            )
            .finally(Expr::val(None::<Uuid>));
            let rows = read::Entity::find()
                .select_only()
                .column(read::Column::KnowledgeId)
                .column_as(Expr::col(read::Column::KnowledgeId).count(), "reads")
                .column_as(Expr::expr(task_expr).count_distinct(), "tasks")
                .filter(read::Column::TenantId.eq(tenant_id))
                .filter(read::Column::KnowledgeId.is_in(chunk.iter().copied()))
                .filter(read::Column::Day.gte(cutoff_day))
                .filter(read::Column::ByAgent.eq(true))
                .group_by(read::Column::KnowledgeId)
                .into_tuple::<(Uuid, i64, i64)>()
                .all(self.connection)
                .await?;
            for (id, reads, tasks) in rows {
                counts.insert(
                    id,
                    AgentReadCounts {
                        reads: u64::try_from(reads).unwrap_or(0),
                        tasks: u64::try_from(tasks).unwrap_or(0),
                    },
                );
            }
        }
        Ok(counts)
    }
}
