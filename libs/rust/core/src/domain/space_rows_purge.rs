use std::slice::from_ref;
use std::sync::Arc;

use futures_util::{FutureExt, future::BoxFuture};
use lorebay_storage::{
    Erasure, ErasureCause, ErasureParts, KeyRange, PurgeClass, PurgeFunction, PurgeRequest,
    PurgeStep, Scope, ScopeKind, StorageError, covering_tombstones, erase,
};
use sea_orm::sea_query::{DeleteStatement, Expr, ExprTrait, Order, Query, SelectStatement};
use sea_orm::{
    ColumnTrait, Condition, ConnectionTrait, DatabaseTransaction, DbErr, EntityTrait, Iterable,
    PrimaryKeyToColumn, QueryFilter, QuerySelect,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::Write;
use crate::entity::{
    agent_arrival as arrival, agent_departure_notice as notice, member, space,
    space_agent_approval as approval, space_checkpoint as checkpoint, space_goal as goal,
    space_goal_check as goal_check, space_goal_finding as finding,
    space_goal_period as goal_period, space_goal_plan as plan, space_goal_plan_drop as plan_drop,
    space_goal_plan_item as plan_item, space_goal_plan_item_check as plan_item_check,
    space_goal_plan_milestone as plan_milestone,
    space_goal_plan_milestone_check as plan_milestone_check,
    space_goal_proposal_version as goal_proposal_version, space_goal_pursuit as pursuit,
    space_goal_round as round, space_goal_round_decision as round_decision,
    space_goal_round_found as round_found, space_goal_spend_report as spend_report,
    space_goal_term_check as term_check, space_goal_terms as terms,
    space_goal_update as goal_update, space_goal_update_result as update_result,
    space_goal_verifier as verifier, space_hold as hold, space_knowledge as knowledge,
    space_knowledge_approval_outcome as approval_outcome, space_knowledge_mark as knowledge_mark,
    space_knowledge_mark_outcome as knowledge_mark_outcome, space_knowledge_proposal as proposal,
    space_knowledge_proposal_revision as proposal_revision,
    space_knowledge_proposal_view as proposal_view, space_knowledge_read as knowledge_read,
    space_knowledge_version as knowledge_version, space_member_suggestion as suggestion,
    space_member_suggestion_anchor as suggestion_anchor, space_person_request as request,
    space_personal_context as context, space_personal_context_proposal as context_proposal,
    space_request_assignment as assignment, space_request_attachment_span as span,
    space_request_hold as request_hold, space_request_opener as request_opener,
    space_request_relay as relay, space_request_rotation as rotation,
    space_search_name as search_name, space_slug as slug, space_step_up as step_up,
    space_task as task, space_task_blocker as blocker,
    space_task_goal_history as task_goal_history, space_task_knowledge as task_knowledge,
    space_task_result as result, space_task_result_decision as decision,
    space_task_result_deliverable as deliverable, space_task_result_open_note as note,
    space_task_verdict as verdict, space_task_verified_item as item,
    space_task_verified_outcome as outcome,
};
use crate::repository::{
    AgentArrivalRepository, AgentDepartureNoticeRepository, MemberRepository, SpaceRepository,
    SpaceSlugRepository,
};

/// Registers space row purging and the cleanup replayed when a tombstone is restored.
pub fn space_rows_purge_functions() -> Vec<Arc<dyn PurgeFunction>> {
    vec![Arc::new(SpaceRowsPurge)]
}

/// Checks the scope's deletion, then advances one bounded batch of a crate's child-first row purge.
/// `Corrupt` for a scope that is not of `kind` or not deleted, or for a key range.
pub async fn purge_row_batches<F, Fut>(
    tx: &DatabaseTransaction,
    request: &PurgeRequest<'_>,
    kind: ScopeKind,
    step_count: usize,
    remove: F,
) -> Result<PurgeStep, StorageError>
where
    F: FnMut(usize, u64) -> Fut,
    Fut: Future<Output = Result<u64, StorageError>>,
{
    if request.scope.kind != kind || request.to.is_some() {
        return Err(StorageError::Corrupt);
    }
    require_deletion(tx, request.scope).await?;
    let last_key =
        remove_next_batch(request.from, step_count, request.row_ceiling(), remove).await?;
    Ok(PurgeStep {
        done: last_key.is_none(),
        last_key,
    })
}

/// `Corrupt` unless a deletion tombstone names exactly this scope.
pub async fn require_deletion(tx: &DatabaseTransaction, scope: &Scope) -> Result<(), StorageError> {
    if covering_tombstones(tx, from_ref(scope))
        .await?
        .iter()
        .any(|row| row.cause == ErasureCause::Deletion)
    {
        return Ok(());
    }
    Err(StorageError::Corrupt)
}

/// Deletes the `scope` rows with the lowest primary keys, at most `limit` of them.
pub fn delete_batch<E: EntityTrait>(
    entity: E,
    scope: impl Into<Condition>,
    limit: u64,
) -> DeleteStatement {
    let scope = scope.into();
    let columns = E::PrimaryKey::iter()
        .map(PrimaryKeyToColumn::into_column)
        .collect::<Vec<_>>();
    let mut keys = Query::select();
    keys.columns(columns.iter().copied())
        .from(entity)
        .cond_where(scope.clone())
        .order_by_columns(columns.iter().copied().map(|column| (column, Order::Asc)))
        .limit(limit);
    let key = if let [column] = columns.as_slice() {
        column.into_expr()
    } else {
        Expr::tuple(columns.into_iter().map(ColumnTrait::into_expr))
    };
    Query::delete()
        .from_table(entity)
        .cond_where(scope)
        .and_where(key.in_subquery(keys))
        .to_owned()
}

/// Runs the steps from `cursor` to the first that removes rows, and returns where to resume.
pub(super) async fn remove_next_batch<F, Fut>(
    cursor: Option<&str>,
    step_count: usize,
    limit: u64,
    mut remove: F,
) -> Result<Option<String>, StorageError>
where
    F: FnMut(usize, u64) -> Fut,
    Fut: Future<Output = Result<u64, StorageError>>,
{
    let (start, mut removed) = cursor.map(parse_cursor).transpose()?.unwrap_or((0, 0));
    if start >= step_count {
        return Err(StorageError::Corrupt);
    }
    for step in start..step_count {
        let rows = remove(step, limit).await?;
        if rows != 0 {
            let total = removed.checked_add(rows).ok_or(StorageError::Corrupt)?;
            return Ok(Some(format!("{step:02}:{total}")));
        }
        removed = 0;
    }
    Ok(None)
}

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct SpaceRows {
    space_id: Uuid,
    at_millis: i64,
}

impl SpaceRows {
    pub(super) async fn erase(&self, write: &mut Write<'_>, tenant: Uuid) -> anyhow::Result<()> {
        let journal = write.personal_context_erasure()?;
        let erasure = Erasure::builder()
            .scope(Scope {
                kind: ScopeKind::Space,
                id: self.space_id,
            })
            .tenant_id(Some(tenant))
            .space_id(Some(self.space_id))
            .cause(ErasureCause::Deletion)
            .class(PurgeClass::Day)
            .build();
        let parts = ErasureParts::from([(PART.to_owned(), serde_json::to_value(self)?)]);
        let record = erase(
            write.transaction(),
            journal.registry(),
            from_ref(&erasure),
            &parts,
        )
        .await?;
        write.record_erasure(record);
        Ok(())
    }
}

pub(super) async fn end_space_access(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    rows: &SpaceRows,
) -> Result<(), DbErr> {
    MemberRepository::builder()
        .connection(tx)
        .build()
        .remove_people_for_space(rows.space_id, rows.at_millis)
        .await?;
    SpaceSlugRepository::builder()
        .connection(tx)
        .build()
        .delete_for_space(rows.space_id)
        .await?;
    AgentArrivalRepository::builder()
        .connection(tx)
        .build()
        .delete_for_space(tenant, rows.space_id)
        .await?;
    AgentDepartureNoticeRepository::builder()
        .connection(tx)
        .build()
        .delete_for_space(rows.space_id)
        .await?;
    Ok(())
}

const PART: &str = "core.space_rows";
pub(super) const PURGE_STEPS: usize = 51;

struct SpaceRowsPurge;

impl PurgeFunction for SpaceRowsPurge {
    fn name(&self) -> &'static str {
        PART
    }

    fn scope_kind(&self) -> ScopeKind {
        ScopeKind::Space
    }

    fn cause(&self) -> ErasureCause {
        ErasureCause::Deletion
    }

    fn split<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        _scope: &'a Scope,
        _after: Option<&'a str>,
        _limit: u64,
    ) -> BoxFuture<'a, Result<Vec<KeyRange>, StorageError>> {
        async { Ok(Vec::new()) }.boxed()
    }

    fn purge<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        request: &'a PurgeRequest<'a>,
    ) -> BoxFuture<'a, Result<PurgeStep, StorageError>> {
        purge_row_batches(
            tx,
            request,
            ScopeKind::Space,
            PURGE_STEPS,
            move |step, limit| async move {
                Ok(purge_space_batch(tx, request.scope.id, step, limit)
                    .await
                    .map_err(anyhow::Error::from)?)
            },
        )
        .boxed()
    }

    fn replay<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        part: &'a Value,
    ) -> BoxFuture<'a, Result<(), StorageError>> {
        async move {
            let rows: SpaceRows =
                serde_json::from_value(part.clone()).map_err(|_| StorageError::Corrupt)?;
            let space = SpaceRepository::builder()
                .connection(tx)
                .build()
                .by_id_including_deleted(rows.space_id)
                .await
                .map_err(anyhow::Error::from)?;
            if let Some(space) = space {
                end_space_access(tx, space.tenant_id, &rows)
                    .await
                    .map_err(anyhow::Error::from)?;
            }
            Ok(())
        }
        .boxed()
    }
}

fn parse_cursor(cursor: &str) -> Result<(usize, u64), StorageError> {
    let (step, rows) = cursor.split_once(':').ok_or(StorageError::Corrupt)?;
    Ok((
        step.parse().map_err(|_| StorageError::Corrupt)?,
        rows.parse().map_err(|_| StorageError::Corrupt)?,
    ))
}

pub(super) async fn purge_space_batch(
    tx: &DatabaseTransaction,
    id: Uuid,
    step: usize,
    limit: u64,
) -> Result<u64, DbErr> {
    // The purge cursor persists these step numbers across restarts.
    if step == 0 {
        let removed = purge_suggestions(tx, id, limit).await?;
        if removed != 0 {
            return Ok(removed);
        }
    }
    if step < 3 {
        return purge_goal_updates(tx, id, step, limit).await;
    }
    let step = step - 3;
    let delete = match step {
        0..=5 => request_relation_batch(id, step, limit),
        6..=9 | 12..=14 => request_and_knowledge_batch(id, step, limit),
        10 => return clear_proposals(tx, id, limit).await,
        11 => return clear_knowledge_versions(tx, id, limit).await,
        15..=23 => task_child_batch(id, step, limit),
        24 => return clear_task_links(tx, id, limit).await,
        25..=30 => goal_plan_batch(id, step, limit)?,
        31 => delete_batch(task::Entity, task::Column::SpaceId.eq(id), limit),
        32..=47 => goal_and_space_batch(id, step, limit)?,
        _ => return Err(DbErr::Custom("Unknown space purge step".into())),
    };
    Ok(tx.execute(&delete).await?.rows_affected())
}

fn goal_plan_batch(id: Uuid, step: usize, limit: u64) -> Result<DeleteStatement, DbErr> {
    Ok(match step {
        25 => delete_batch(
            plan_drop::Entity,
            plan_drop::Column::PlanId.in_subquery(plan_ids(id)),
            limit,
        ),
        26 => delete_batch(
            plan_item_check::Entity,
            plan_item_check::Column::PlanId.in_subquery(plan_ids(id)),
            limit,
        ),
        27 => delete_batch(
            plan_item::Entity,
            plan_item::Column::PlanId.in_subquery(plan_ids(id)),
            limit,
        ),
        28 => delete_batch(
            plan_milestone_check::Entity,
            plan_milestone_check::Column::PlanId.in_subquery(plan_ids(id)),
            limit,
        ),
        29 => delete_batch(
            plan_milestone::Entity,
            plan_milestone::Column::PlanId.in_subquery(plan_ids(id)),
            limit,
        ),
        30 => delete_batch(plan::Entity, plan::Column::SpaceId.eq(id), limit),
        _ => return Err(DbErr::Custom("Unknown space purge step".into())),
    })
}

fn goal_and_space_batch(id: Uuid, step: usize, limit: u64) -> Result<DeleteStatement, DbErr> {
    Ok(match step {
        32 => delete_batch(
            finding::Entity,
            finding::Column::GoalId.in_subquery(goal_ids(id)),
            limit,
        ),
        33 => delete_batch(
            round_decision::Entity,
            round_decision::Column::RoundId.in_subquery(round_ids(id)),
            limit,
        ),
        34 => delete_batch(
            round_found::Entity,
            round_found::Column::RoundId.in_subquery(round_ids(id)),
            limit,
        ),
        35 => delete_batch(
            round::Entity,
            round::Column::GoalId.in_subquery(goal_ids(id)),
            limit,
        ),
        36 => delete_batch(
            term_check::Entity,
            term_check::Column::GoalId.in_subquery(goal_ids(id)),
            limit,
        ),
        37 => delete_batch(
            goal_check::Entity,
            goal_check::Column::GoalId.in_subquery(goal_ids(id)),
            limit,
        ),
        38 => delete_batch(
            terms::Entity,
            terms::Column::GoalId.in_subquery(goal_ids(id)),
            limit,
        ),
        39 => delete_batch(
            verifier::Entity,
            verifier::Column::GoalId.in_subquery(goal_ids(id)),
            limit,
        ),
        40 => delete_batch(pursuit::Entity, pursuit::Column::SpaceId.eq(id), limit),
        41 => delete_batch(spend_report::Entity, spend_reports_in_space(id), limit),
        42 => delete_batch(goal::Entity, goal::Column::SpaceId.eq(id), limit),
        43 => delete_batch(hold::Entity, hold::Column::SpaceId.eq(id), limit),
        44 => delete_batch(member::Entity, member::Column::SpaceId.eq(id), limit),
        45 => delete_batch(slug::Entity, slug::Column::SpaceId.eq(id), limit),
        46 => delete_batch(
            search_name::Entity,
            search_name::Column::SpaceId.eq(id),
            limit,
        ),
        47 => delete_batch(space::Entity, space::Column::Id.eq(id), limit),
        _ => return Err(DbErr::Custom("Unknown space purge step".into())),
    })
}

fn request_relation_batch(id: Uuid, step: usize, limit: u64) -> DeleteStatement {
    match step {
        0 => delete_batch(
            step_up::Entity,
            Condition::any()
                .add(step_up::Column::RequestId.in_subquery(request_ids(id)))
                .add(step_up::Column::GoalId.in_subquery(goal_ids(id))),
            limit,
        ),
        1 => delete_batch(
            request_opener::Entity,
            request_opener::Column::RequestId.in_subquery(request_ids(id)),
            limit,
        ),
        2 => delete_batch(
            approval::Entity,
            Condition::any()
                .add(approval::Column::MemberId.in_subquery(ids(
                    member::Entity,
                    member::Column::Id,
                    member::Column::SpaceId.eq(id),
                )))
                .add(approval::Column::RequestId.in_subquery(request_ids(id))),
            limit,
        ),
        3 => delete_batch(
            assignment::Entity,
            assignment::Column::RequestId.in_subquery(request_ids(id)),
            limit,
        ),
        4 => delete_batch(
            span::Entity,
            span::Column::SpaceId
                .eq(id)
                .or(span::Column::RequestId.in_subquery(request_ids(id))),
            limit,
        ),
        _ => delete_batch(
            request_hold::Entity,
            request_hold::Column::SpaceId
                .eq(id)
                .or(request_hold::Column::RequestId.in_subquery(request_ids(id))),
            limit,
        ),
    }
}

fn request_and_knowledge_batch(id: Uuid, step: usize, limit: u64) -> DeleteStatement {
    match step {
        6 => delete_batch(relay::Entity, relay::Column::SpaceId.eq(id), limit),
        7 => delete_batch(rotation::Entity, rotation::Column::SpaceId.eq(id), limit),
        8 => delete_batch(
            arrival::Entity,
            Condition::any()
                .add(arrival::Column::SpaceId.eq(id))
                .add(arrival::Column::RequestId.in_subquery(request_ids(id)))
                .add(arrival::Column::TaskId.in_subquery(task_ids(id))),
            limit,
        ),
        9 => delete_batch(notice::Entity, notice::Column::SpaceId.eq(id), limit),
        12 => delete_batch(knowledge::Entity, knowledge::Column::SpaceId.eq(id), limit),
        13 => delete_batch(
            context_proposal::Entity,
            context_proposal::Column::SpaceId.eq(id),
            limit,
        ),
        _ => delete_batch(context::Entity, context::Column::SpaceId.eq(id), limit),
    }
}

fn task_child_batch(id: Uuid, step: usize, limit: u64) -> DeleteStatement {
    match step {
        15 => delete_batch(
            decision::Entity,
            decision::Column::TaskResultId.in_subquery(result_ids(id)),
            limit,
        ),
        16 => delete_batch(
            deliverable::Entity,
            deliverable::Column::TaskResultId.in_subquery(result_ids(id)),
            limit,
        ),
        17 => delete_batch(
            note::Entity,
            note::Column::TaskResultId.in_subquery(result_ids(id)),
            limit,
        ),
        18 => delete_batch(
            outcome::Entity,
            outcome::Column::VerifiedItemId.in_subquery(ids(
                item::Entity,
                item::Column::Id,
                item::Column::TaskResultId.in_subquery(result_ids(id)),
            )),
            limit,
        ),
        19 => delete_batch(
            item::Entity,
            item::Column::TaskResultId.in_subquery(result_ids(id)),
            limit,
        ),
        20 => delete_batch(verdict::Entity, verdict::Column::SpaceId.eq(id), limit),
        21 => delete_batch(
            result::Entity,
            result::Column::TaskId.in_subquery(task_ids(id)),
            limit,
        ),
        22 => delete_batch(
            checkpoint::Entity,
            checkpoint::Column::TaskId.in_subquery(task_ids(id)),
            limit,
        ),
        _ => delete_batch(request::Entity, request::Column::SpaceId.eq(id), limit),
    }
}

// A proposal leaves no earlier than its kept revisions, so none of its text outlives it.
async fn clear_proposals(tx: &DatabaseTransaction, id: Uuid, limit: u64) -> Result<u64, DbErr> {
    let versions = delete_batch(
        goal_proposal_version::Entity,
        goal_proposal_version::Column::RequestId.in_subquery(ids(
            request::Entity,
            request::Column::Id,
            request::Column::SpaceId.eq(id),
        )),
        limit,
    );
    let removed = tx.execute(&versions).await?.rows_affected();
    if removed != 0 {
        return Ok(removed);
    }
    let scope = proposal::Column::SpaceId.eq(id);
    let proposal_scope = ids(proposal::Entity, proposal::Column::Id, scope.clone());
    let approval_outcomes = delete_batch(
        approval_outcome::Entity,
        approval_outcome::Column::SpaceId.eq(id),
        limit,
    );
    let removed = tx.execute(&approval_outcomes).await?.rows_affected();
    if removed != 0 {
        return Ok(removed);
    }
    let views = delete_batch(
        proposal_view::Entity,
        proposal_view::Column::ProposalId.in_subquery(proposal_scope.clone()),
        limit,
    );
    let removed = tx.execute(&views).await?.rows_affected();
    if removed != 0 {
        return Ok(removed);
    }
    let revisions = delete_batch(
        proposal_revision::Entity,
        proposal_revision::Column::ProposalId.in_subquery(proposal_scope),
        limit,
    );
    let removed = tx.execute(&revisions).await?.rows_affected();
    if removed != 0 {
        return Ok(removed);
    }
    let proposals = delete_batch(proposal::Entity, scope, limit);
    Ok(tx.execute(&proposals).await?.rows_affected())
}

// Tasks' Knowledge links, mark outcomes and marks go before the versions and entries they name.
async fn clear_knowledge_versions(
    tx: &DatabaseTransaction,
    id: Uuid,
    limit: u64,
) -> Result<u64, DbErr> {
    let links = delete_batch(
        task_knowledge::Entity,
        task_knowledge::Column::SpaceId.eq(id),
        limit,
    );
    let removed = tx.execute(&links).await?.rows_affected();
    if removed != 0 {
        return Ok(removed);
    }
    let outcomes = delete_batch(
        knowledge_mark_outcome::Entity,
        knowledge_mark_outcome::Column::SpaceId.eq(id),
        limit,
    );
    let removed = tx.execute(&outcomes).await?.rows_affected();
    if removed != 0 {
        return Ok(removed);
    }
    let marks = delete_batch(
        knowledge_mark::Entity,
        knowledge_mark::Column::SpaceId.eq(id),
        limit,
    );
    let removed = tx.execute(&marks).await?.rows_affected();
    if removed != 0 {
        return Ok(removed);
    }
    if let Some(tenant_id) = space::Entity::find_by_id(id)
        .select_only()
        .column(space::Column::TenantId)
        .into_tuple::<Uuid>()
        .one(tx)
        .await?
    {
        let reads = delete_batch(
            knowledge_read::Entity,
            knowledge_read::Column::TenantId
                .eq(tenant_id)
                .and(knowledge_read::Column::SpaceId.eq(id)),
            limit,
        );
        let removed = tx.execute(&reads).await?.rows_affected();
        if removed != 0 {
            return Ok(removed);
        }
    }
    let versions = delete_batch(
        knowledge_version::Entity,
        knowledge_version::Column::KnowledgeId.in_subquery(ids(
            knowledge::Entity,
            knowledge::Column::Id,
            knowledge::Column::SpaceId.eq(id),
        )),
        limit,
    );
    Ok(tx.execute(&versions).await?.rows_affected())
}

async fn clear_task_links(tx: &DatabaseTransaction, id: Uuid, limit: u64) -> Result<u64, DbErr> {
    let blockers = delete_batch(blocker::Entity, blocker::Column::SpaceId.eq(id), limit);
    let removed = tx.execute(&blockers).await?.rows_affected();
    if removed != 0 {
        return Ok(removed);
    }
    let goal_history = delete_batch(
        task_goal_history::Entity,
        task_goal_history::Column::SpaceId.eq(id),
        limit,
    );
    let removed = tx.execute(&goal_history).await?.rows_affected();
    if removed != 0 {
        return Ok(removed);
    }
    let scope = task::Column::SpaceId.eq(id).and(
        task::Column::ParentId
            .is_not_null()
            .or(task::Column::CancelOf.is_not_null()),
    );
    Ok(task::Entity::update_many()
        .filter(scope.clone())
        .filter(
            task::Column::Id.in_subquery(
                ids(task::Entity, task::Column::Id, scope)
                    .order_by(task::Column::Id, Order::Asc)
                    .limit(limit)
                    .to_owned(),
            ),
        )
        .col_expr(task::Column::ParentId, Expr::value(Option::<Uuid>::None))
        .col_expr(task::Column::CancelOf, Expr::value(Option::<Uuid>::None))
        .exec(tx)
        .await?
        .rows_affected)
}

fn goal_ids(id: Uuid) -> SelectStatement {
    ids(goal::Entity, goal::Column::Id, goal::Column::SpaceId.eq(id))
}

fn spend_reports_in_space(id: Uuid) -> Condition {
    let tenant = ids(
        space::Entity,
        space::Column::TenantId,
        space::Column::Id.eq(id),
    );
    Condition::all()
        .add(spend_report::Column::TenantId.in_subquery(tenant))
        .add(spend_report::Column::GoalId.in_subquery(goal_ids(id)))
}

fn plan_ids(id: Uuid) -> SelectStatement {
    ids(plan::Entity, plan::Column::Id, plan::Column::SpaceId.eq(id))
}

fn round_ids(id: Uuid) -> SelectStatement {
    ids(
        round::Entity,
        round::Column::Id,
        round::Column::GoalId.in_subquery(goal_ids(id)),
    )
}

fn task_ids(id: Uuid) -> SelectStatement {
    ids(task::Entity, task::Column::Id, task::Column::SpaceId.eq(id))
}

fn request_ids(id: Uuid) -> SelectStatement {
    ids(
        request::Entity,
        request::Column::Id,
        request::Column::SpaceId.eq(id),
    )
}

fn result_ids(id: Uuid) -> SelectStatement {
    ids(
        result::Entity,
        result::Column::Id,
        result::Column::TaskId.in_subquery(task_ids(id)),
    )
}

pub(super) fn ids<E: EntityTrait>(entity: E, column: E::Column, scope: Expr) -> SelectStatement {
    Query::select()
        .column(column)
        .from(entity)
        .and_where(scope)
        .to_owned()
}

async fn purge_goal_updates(
    tx: &DatabaseTransaction,
    id: Uuid,
    step: usize,
    limit: u64,
) -> Result<u64, DbErr> {
    let updates = Query::select()
        .column(goal_update::Column::Id)
        .from(goal_update::Entity)
        .and_where(goal_update::Column::SpaceId.eq(id))
        .to_owned();
    let delete = match step {
        0 => delete_batch(
            update_result::Entity,
            update_result::Column::UpdateId.in_subquery(updates),
            limit,
        ),
        1 => delete_batch(
            goal_update::Entity,
            goal_update::Column::SpaceId.eq(id),
            limit,
        ),
        2 => delete_batch(
            goal_period::Entity,
            goal_period::Column::GoalId.in_subquery(goal_ids(id)),
            limit,
        ),
        _ => return Err(DbErr::Custom("Unknown goal update purge step".into())),
    };
    Ok(tx.execute(&delete).await?.rows_affected())
}

async fn purge_suggestions(tx: &DatabaseTransaction, id: Uuid, limit: u64) -> Result<u64, DbErr> {
    // Space-scope purges sweep the anchors before their suggestions, keeping persisted step numbers.
    let anchors = tx
        .execute(&delete_batch(
            suggestion_anchor::Entity,
            suggestion_anchor::Column::SpaceId.eq(id),
            limit,
        ))
        .await?
        .rows_affected();
    if anchors != 0 {
        return Ok(anchors);
    }
    let scope = suggestion::Column::SpaceId
        .eq(id)
        .and(suggestion::Column::CorrectsId.is_not_null());
    let cleared = suggestion::Entity::update_many()
        .filter(scope.clone())
        .filter(
            suggestion::Column::Id.in_subquery(
                ids(suggestion::Entity, suggestion::Column::Id, scope)
                    .order_by(suggestion::Column::Id, Order::Asc)
                    .limit(limit)
                    .to_owned(),
            ),
        )
        .col_expr(
            suggestion::Column::CorrectsId,
            Expr::value(Option::<Uuid>::None),
        )
        .exec(tx)
        .await?
        .rows_affected;
    if cleared != 0 {
        return Ok(cleared);
    }
    Ok(tx
        .execute(&delete_batch(
            suggestion::Entity,
            suggestion::Column::SpaceId.eq(id),
            limit,
        ))
        .await?
        .rows_affected())
}
