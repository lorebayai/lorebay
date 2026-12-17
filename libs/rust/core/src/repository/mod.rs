use std::collections::HashMap;

use sea_orm::sea_query::IntoColumnRef;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QueryOrder,
    QuerySelect, Select,
};
use uuid::Uuid;

pub(crate) use agent_activity::AgentActivityRepository;
pub(crate) use agent_approval::AgentApprovalRepository;
pub(crate) use agent_file::{
    AgentFileRepository, SpaceFileAfter, SpaceFileListRequest, TaskFileAfter,
};
pub(crate) use checkpoint::CheckpointRepository;
pub(crate) use knowledge::{
    KnowledgeListRequest, KnowledgeListRow, KnowledgeRepository, KnowledgeRuleRow,
};
pub(crate) use knowledge_version::{KnowledgeVersionRepository, KnowledgeVersionRow};
pub use member::SpaceMemberCounts;
pub(crate) use member::{
    GroupedPersonRecord, GroupedRosterAfter, GroupedRosterQuery, MemberRepository,
};
pub(crate) use person::{PeopleAfter, PeopleQuery, PersonListRow, PersonRepository};
pub(crate) use person_request::{
    PersonRequestAfter, PersonRequestListRequest, PersonRequestRepository,
};
pub(crate) use space::SpaceRepository;
pub(crate) use space_slug::SpaceSlugRepository;
pub(crate) use task::{NamespaceTaskAfter, NamespaceTaskQuery, TaskListFilter, TaskRepository};
pub(crate) use task_result::TaskResultRepository;
pub(crate) use task_result_decision::TaskResultDecisionRepository;
pub(crate) use task_result_deliverable::TaskResultDeliverableRepository;
pub(crate) use task_result_open_note::TaskResultOpenNoteRepository;
pub(crate) use task_verified_item::TaskVerifiedItemRepository;
pub(crate) use task_verified_outcome::TaskVerifiedOutcomeRepository;
pub(crate) use tenant::TenantRepository;
pub(crate) use tenant_slug::TenantSlugRepository;

mod agent_activity;
mod agent_approval;
mod agent_departure_notice;
pub(crate) use agent_departure_notice::AgentDepartureNoticeRepository;
mod agent_file;
mod checkpoint;
mod knowledge;
mod knowledge_proposal;
pub(crate) use knowledge_proposal::KnowledgeProposalRepository;
mod knowledge_version;
mod member;
mod person;
mod person_request;
mod space;
mod space_slug;
mod task;
mod task_result;
mod task_result_decision;
mod task_result_deliverable;
mod task_result_open_note;
mod task_snapshot;
mod task_verified_item;
mod task_verified_outcome;
mod tenant;
mod tenant_slug;

mod request_assignment;
mod request_hold;
pub(crate) use request_hold::RequestHoldRepository;
mod request_rotation;
pub(crate) use request_assignment::RequestAssignmentRepository;
pub(crate) use request_rotation::RequestRotationRepository;

mod waiting_request;
pub(crate) use waiting_request::*;

pub(crate) async fn count_by_space<E, C>(
    connection: &C,
    query: Select<E>,
    space_column: E::Column,
    id_column: E::Column,
    spaces: &[Uuid],
) -> Result<HashMap<Uuid, u64>, DbErr>
where
    E: EntityTrait,
    E::Column: IntoColumnRef,
    C: ConnectionTrait,
{
    if spaces.is_empty() {
        return Ok(HashMap::new());
    }
    Ok(query
        .filter(space_column.is_in(spaces.iter().copied()))
        .select_only()
        .column(space_column)
        .column_as(id_column.count(), "total")
        .group_by(space_column)
        .into_tuple::<(Uuid, i64)>()
        .all(connection)
        .await?
        .into_iter()
        .map(|(space_id, total)| (space_id, total as u64))
        .collect())
}

// Keep multi-column inserts and IN clauses well below SQLite's 32,766 and Postgres's 65,535 bind-parameter limits.
pub(crate) const RESULT_BATCH: usize = 500;

pub(crate) async fn insert_batched<E, C>(
    connection: &C,
    models: Vec<E::ActiveModel>,
) -> Result<(), DbErr>
where
    E: EntityTrait,
    E::ActiveModel: ActiveModelTrait<Entity = E> + Send,
    C: ConnectionTrait,
{
    let mut models = models.into_iter();
    loop {
        let batch: Vec<_> = models.by_ref().take(RESULT_BATCH).collect();
        if batch.is_empty() {
            break;
        }
        E::insert_many(batch).exec(connection).await?;
    }
    Ok(())
}

pub(crate) async fn for_results_batched<E, C>(
    connection: &C,
    result_col: E::Column,
    order_col: E::Column,
    result_ids: &[Uuid],
) -> Result<Vec<E::Model>, DbErr>
where
    E: EntityTrait,
    E::Column: ColumnTrait,
    C: ConnectionTrait,
{
    let mut rows = Vec::new();
    for chunk in result_ids.chunks(RESULT_BATCH) {
        rows.extend(
            E::find()
                .filter(result_col.is_in(chunk.iter().copied()))
                .order_by_asc(result_col)
                .order_by_asc(order_col)
                .all(connection)
                .await?,
        );
    }
    Ok(rows)
}

pub(crate) async fn delete_by_uuid_batched<E, C>(
    connection: &C,
    col: E::Column,
    ids: &[Uuid],
) -> Result<(), DbErr>
where
    E: EntityTrait,
    E::Column: ColumnTrait,
    C: ConnectionTrait,
{
    for chunk in ids.chunks(RESULT_BATCH) {
        E::delete_many()
            .filter(col.is_in(chunk.iter().copied()))
            .exec(connection)
            .await?;
    }
    Ok(())
}

pub(crate) async fn result_ids_matching_keyword_batched<E, C>(
    connection: &C,
    result_col: E::Column,
    text_cols: &[E::Column],
    result_ids: &[Uuid],
    keyword: &str,
) -> Result<Vec<Uuid>, DbErr>
where
    E: EntityTrait,
    E::Column: ColumnTrait + IntoColumnRef + Copy,
    C: ConnectionTrait,
{
    let backend = connection.get_database_backend();
    let condition = knowledge::keyword_condition(
        backend,
        keyword,
        text_cols
            .iter()
            .map(|col| (E::default(), *col).into_column_ref()),
    );
    let mut matched = Vec::new();
    for chunk in result_ids.chunks(RESULT_BATCH) {
        matched.extend(
            E::find()
                .select_only()
                .column(result_col)
                .filter(result_col.is_in(chunk.iter().copied()))
                .filter(condition.clone())
                .distinct()
                .into_tuple::<Uuid>()
                .all(connection)
                .await?,
        );
    }
    Ok(matched)
}
