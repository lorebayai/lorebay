pub(crate) use member_suggestion::*;
mod member_suggestion;
pub(crate) use member_suggestion_anchor::*;
mod member_suggestion_anchor;
use std::collections::{BTreeMap, HashMap};
use std::iter::from_fn;

use lorebay_storage::{ScopeKind, scope_has_tombstone};
use sea_orm::sea_query::{CaseStatement, Expr, ExprTrait, IntoColumnRef};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, ConnectionTrait, DbErr, EntityTrait, QueryFilter,
    QueryOrder, QuerySelect, Select,
};
use uuid::Uuid;

use crate::StoredReason;
#[derive(Clone, Copy)]
pub(crate) enum DepartureSpaces<'a> {
    Selected(&'a [Uuid]),
    Tenant(Uuid, Option<Uuid>),
}

impl DepartureSpaces<'_> {
    fn filter(self, tenant_id: impl ColumnTrait, space_id: impl ColumnTrait) -> Condition {
        match self {
            Self::Selected(spaces) => Condition::all().add(space_id.is_in(spaces.iter().copied())),
            Self::Tenant(tenant, space) => Condition::all()
                .add(tenant_id.eq(tenant))
                .add_option(space.map(|id| space_id.eq(id))),
        }
    }
}

fn grouped_reason(
    id: impl ColumnTrait,
    reason: impl ColumnTrait,
    groups: &BTreeMap<&StoredReason, Vec<Uuid>>,
    value: impl Fn(&StoredReason) -> sea_orm::Value,
) -> Expr {
    if let Some((&reason, _)) = groups.first_key_value().filter(|_| groups.len() == 1) {
        return Expr::value(value(reason));
    }
    let mut cases = CaseStatement::new();
    for (&reason, ids) in groups {
        cases = cases.case(id.is_in(ids.iter().copied()), value(reason));
    }
    cases.finally(Expr::col(reason)).into()
}

fn reason_batches<'a>(
    groups: &'a BTreeMap<&'a StoredReason, Vec<Uuid>>,
) -> impl Iterator<Item = BTreeMap<&'a StoredReason, Vec<Uuid>>> + 'a {
    let mut rows = groups
        .iter()
        .flat_map(|(&reason, ids)| ids.iter().map(move |&id| (reason, id)));
    from_fn(move || {
        let mut batch = BTreeMap::<_, Vec<_>>::new();
        for (reason, id) in rows.by_ref().take(RESULT_BATCH) {
            batch.entry(reason).or_default().push(id);
        }
        (!batch.is_empty()).then_some(batch)
    })
}

pub(crate) use agent_activity::AgentActivityRepository;
pub(crate) use agent_approval::AgentApprovalRepository;
pub(crate) use agent_arrival::{AckSessionKey, AgentArrivalRepository};
pub(crate) use agent_file::{
    AgentFileRepository, RankedFileListRequest, SpaceFileAfter, SpaceFileListRequest,
    TaskFileAfter, listed_file_condition, live_version_condition, non_capture_file_condition,
    published_attachment_condition, readable_attachment_condition, review_attachment_condition,
    task_file_rank, visible_files_query,
};
pub(crate) use agent_file_report::AgentFileReportRepository;
pub(crate) use agent_file_version::{AgentFileVersionRepository, NamedVersion, live_versions};
pub(crate) use agent_org_join::AgentOrgJoinRepository;
pub(crate) use checkpoint::CheckpointRepository;
pub(crate) use comment::{CommentRecordKey, CommentRepository, CommentThreadSize, CommentVersions};
pub(crate) use comment_target::{CommentTargetRepository, lock_comments};
pub(crate) use knowledge::{
    KnowledgeListRequest, KnowledgeListRow, KnowledgeRepository, KnowledgeRuleRow,
    KnowledgeSearchRow, PublishedFolderEntryRow, folded_entry_name,
};
pub(crate) use knowledge_mark::KnowledgeMarkRepository;
pub(crate) use knowledge_read::{KnowledgeReadRepository, ReadKey};
pub(crate) use knowledge_version::{
    KnowledgeVersionMark, KnowledgeVersionRepository, KnowledgeVersionRow,
};
pub use member::SpaceMemberCounts;
pub(crate) use member::{
    GroupedPersonRecord, GroupedRosterAfter, GroupedRosterQuery, MemberRemovalActor,
    MemberRepository, agent_active_spaces, readable_spaces_subquery, reader_active_spaces,
    reader_spaces_within,
};
pub(crate) use person::{PeopleAfter, PeopleQuery, PersonListRow, PersonRepository};
pub(crate) use person_request::{
    OpenGoalBlock, OutsideParty, PersonRequestAfter, PersonRequestListRequest,
    PersonRequestRepository, folded_request_text,
};
pub(crate) use personal_context::PersonalContextRepository;
pub(crate) use short_link::ShortLinkRepository;
pub(crate) use space::{
    OutsideSpaceRow, OutsideSpaces, SpaceRepository, addressable_space, current_identity_query,
    outside_space_ids,
};
pub(crate) use space_agent_delivery::{
    DeliveryKey, SpaceAgentDeliveryRepository, delivery_active_update, pair_columns,
};
pub(crate) use space_slug::SpaceSlugRepository;
pub(crate) use task::{
    GoalFilter, NamespaceTaskAfter, NamespaceTaskQuery, NewsTasks, TaskListFilter, TaskRepository,
    TaskSnapshot,
};
pub(crate) use task_blocker::TaskBlockerRepository;
pub(crate) use task_goal_history::TaskGoalHistoryRepository;
pub(crate) use task_knowledge::TaskKnowledgeRepository;
pub(crate) use task_outline::{OutlineChildRow, ResultSectionTimes, TaskOutlineRepository};
pub(crate) use task_result::TaskResultRepository;
pub(crate) use task_result_decision::TaskResultDecisionRepository;
pub(crate) use task_result_deliverable::{DeliverableTombstone, TaskResultDeliverableRepository};
pub(crate) use task_result_open_note::TaskResultOpenNoteRepository;
pub(crate) use task_verdict::TaskVerdictRepository;
pub(crate) use task_verified_item::TaskVerifiedItemRepository;
pub(crate) use task_verified_outcome::TaskVerifiedOutcomeRepository;
pub(crate) use tenant::TenantRepository;
pub(crate) use tenant_slug::TenantSlugRepository;

mod agent_activity;
mod agent_approval;
mod agent_arrival;
mod agent_departure_notice;
mod agent_org_join;
pub(crate) use agent_departure_notice::AgentDepartureNoticeRepository;
mod render_job;
pub(crate) use render_job::RenderJobRepository;
mod agent_file;
mod agent_file_report;
pub(crate) mod agent_file_version;
mod checkpoint;
mod comment;
mod comment_target;
mod export;
pub(crate) mod file_text;
pub(crate) use export::{ExportContent, ExportRepository, contents_match, export_read_guard};
mod knowledge;
mod knowledge_approval_outcome;
mod knowledge_mark;
mod knowledge_proposal;
mod knowledge_proposal_revision;
mod knowledge_proposal_view;
mod knowledge_read;
pub(crate) use knowledge_approval_outcome::KnowledgeApprovalOutcomeRepository;
pub(crate) use knowledge_proposal::{
    KnowledgeProposalRepository, OpenProposalMeta, ProposalRequester,
};
pub(crate) use knowledge_proposal_revision::KnowledgeProposalRevisionRepository;
pub(crate) use knowledge_proposal_view::KnowledgeProposalViewRepository;
mod knowledge_version;
mod member;
mod person;
mod person_request;
mod personal_context;
mod pin;
pub(crate) use pin::{PinLockRepository, PinRepository};
mod search_name;
pub(crate) use search_name::{
    KnowledgeName, NameRows, SearchNames, SearchRow, SearchSpaces, current_name,
};
pub(crate) use search_name::{NameKind, SearchNameRepository};
mod short_link;
mod space;
mod space_agent_delivery;
mod space_hold;
pub(crate) use space_hold::{
    active_holds, active_space_holds, app_hold_episodes, delete_hold_history, pending_attachments,
    request_hold_episodes, sync_request_attachments,
};
mod space_slug;
mod task;
mod task_blocker;
mod task_goal_history;
mod task_knowledge;
mod task_outline;
mod task_result;
mod task_result_decision;
mod task_result_deliverable;
mod task_result_open_note;
mod task_snapshot;
mod task_verdict;
mod task_verified_item;
mod task_verified_outcome;
mod tenant;
mod tenant_slug;

mod request_assignment;
mod request_hold;
pub(crate) use request_hold::{
    PickDeadlines, RequestHoldRepository, ResolvedPick, held_void_scope, task_request_scope,
};
mod request_rotation;
pub(crate) use request_assignment::RequestAssignmentRepository;
pub(crate) use request_rotation::RequestRotationRepository;

mod waiting_request;
pub(crate) use waiting_request::*;

/// Leaves out rows under a tombstone of any scope they belong to; `columns` run tenant to version.
pub(crate) fn outside_erased_scopes<E: EntityTrait>(
    query: Select<E>,
    columns: [E::Column; 5],
) -> Select<E> {
    [
        ScopeKind::Tenant,
        ScopeKind::Space,
        ScopeKind::Record,
        ScopeKind::File,
        ScopeKind::Version,
    ]
    .into_iter()
    .zip(columns)
    .fold(query, |query, (kind, column)| {
        query.filter(scope_has_tombstone(kind, column.into_expr()).not())
    })
}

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
    grouped_space_counts(
        connection,
        query.filter(space_column.is_in(spaces.iter().copied())),
        space_column,
        id_column,
    )
    .await
}

pub(crate) async fn grouped_space_counts<E, C>(
    connection: &C,
    query: Select<E>,
    space_column: E::Column,
    id_column: E::Column,
) -> Result<HashMap<Uuid, u64>, DbErr>
where
    E: EntityTrait,
    E::Column: IntoColumnRef,
    C: ConnectionTrait,
{
    Ok(query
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

pub(crate) fn unique_uuids(ids: &[Uuid]) -> Vec<Uuid> {
    let mut unique = ids.to_vec();
    unique.sort_unstable();
    unique.dedup();
    unique
}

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

mod request_relay;
pub(crate) use request_relay::RequestRelayRepository;
mod goal;
pub(crate) use goal::{GoalPageQuery, GoalRepository, goal_rank};

mod goal_check;
mod goal_finding;
mod goal_plan;
mod goal_plan_drop;
mod goal_plan_item;
mod goal_plan_item_check;
mod goal_plan_milestone;
mod goal_plan_milestone_check;
mod goal_pursuit;
mod goal_round;
mod goal_round_decision;
mod goal_round_found;
mod goal_spend_report;
pub(crate) use goal_check::GoalCheckRepository;
pub(crate) use goal_finding::{CheckStanding, GoalFindingRepository, VersionCheckRef};
pub(crate) use goal_plan::GoalPlanRepository;
pub(crate) use goal_plan_drop::GoalPlanDropRepository;
pub(crate) use goal_plan_item::GoalPlanItemRepository;
pub(crate) use goal_plan_item_check::GoalPlanItemCheckRepository;
pub(crate) use goal_plan_milestone::GoalPlanMilestoneRepository;
pub(crate) use goal_plan_milestone_check::GoalPlanMilestoneCheckRepository;
pub(crate) use goal_pursuit::GoalPursuitRepository;
pub(crate) use goal_round::GoalRoundRepository;
pub(crate) use goal_round_decision::GoalRoundDecisionRepository;
pub(crate) use goal_round_found::GoalRoundFoundRepository;
pub(crate) use goal_spend_report::GoalSpendReportRepository;

mod goal_proposal_version;
mod goal_terms;
pub(crate) use goal_proposal_version::GoalProposalVersionRepository;
pub(crate) use goal_terms::GoalTermsRepository;

mod goal_term_check;
pub(crate) use goal_term_check::GoalTermCheckRepository;

mod goal_verifier;
pub(crate) use goal_verifier::GoalVerifierRepository;

mod goal_period;
pub(crate) use goal_period::GoalPeriodRepository;

mod goal_update;
pub(crate) use goal_update::GoalUpdateRepository;

mod goal_update_result;
pub(crate) use goal_update_result::GoalUpdateResultRepository;

mod trim_plan;
mod trim_plan_version;
mod trim_run;
pub(crate) use trim_plan::TrimPlanRepository;
pub(crate) use trim_plan_version::TrimPlanVersionRepository;
pub(crate) use trim_run::TrimRunRepository;
