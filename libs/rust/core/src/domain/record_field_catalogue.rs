use anyhow::{Context, Result, bail, ensure};
use sea_orm::DeriveIden;
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{Asterisk, Expr, ExprTrait, Iden, Query, SelectStatement};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DatabaseTransaction, EntityTrait,
    IntoActiveModel, QueryFilter, QueryResult, QuerySelect, Set,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::operator_record::OperatorRecord;
use super::record_field_goal_catalogue::{
    apply_composite_key_rows, rewrite_json_target, select_goal_family_field,
};
use crate::entity::{space_checkpoint as checkpoint, space_person_request as request};
use crate::repository::folded_request_text;
use crate::search_text::folded_text;

#[derive(Clone, Copy, Debug, DeriveIden, Deserialize, Serialize)]
pub(super) enum FieldTable {
    #[sea_orm(iden = "space_checkpoint")]
    Checkpoint,
    #[sea_orm(iden = "space_task_result_decision")]
    Decision,
    #[sea_orm(iden = "space_goal")]
    Goal,
    #[sea_orm(iden = "space_goal_finding")]
    GoalFinding,
    #[sea_orm(iden = "space_goal_period")]
    GoalPeriod,
    #[sea_orm(iden = "space_goal_plan")]
    GoalPlan,
    #[sea_orm(iden = "space_goal_plan_item")]
    GoalPlanItem,
    #[sea_orm(iden = "space_goal_plan_milestone")]
    GoalPlanMilestone,
    #[sea_orm(iden = "space_goal_proposal_version")]
    GoalProposalVersion,
    #[sea_orm(iden = "space_goal_pursuit")]
    GoalPursuit,
    #[sea_orm(iden = "space_goal_round")]
    GoalRound,
    #[sea_orm(iden = "space_goal_round_decision")]
    GoalRoundDecision,
    #[sea_orm(iden = "space_goal_round_found")]
    GoalRoundFound,
    #[sea_orm(iden = "space_goal_term_check")]
    GoalTermCheck,
    #[sea_orm(iden = "space_goal_terms")]
    GoalTerms,
    #[sea_orm(iden = "space_goal_update")]
    GoalUpdate,
    #[sea_orm(iden = "space_task_result_open_note")]
    OpenNote,
    #[sea_orm(iden = "space_task_verified_outcome")]
    Outcome,
    #[sea_orm(iden = "space_person_request")]
    Request,
    #[sea_orm(iden = "space_request_assignment")]
    RequestAssignment,
    #[sea_orm(iden = "space_request_relay")]
    RequestRelay,
    #[sea_orm(iden = "space_task_result")]
    Result,
    #[sea_orm(iden = "space_member_suggestion")]
    Suggestion,
    #[sea_orm(iden = "space_task")]
    Task,
    #[sea_orm(iden = "space_task_verdict")]
    Verdict,
    #[sea_orm(iden = "space_task_verified_item")]
    Verified,
}

#[derive(Clone, Copy, Debug, DeriveIden, Deserialize, Serialize)]
pub(super) enum FieldColumn {
    AlternativesRuledOut,
    Body,
    Brief,
    BudgetWords,
    CancelWords,
    CheckId,
    CheckpointId,
    Choice,
    ConfidenceReason,
    Constraints,
    CreatedAt,
    DeadEnds,
    DeclineReason,
    Details,
    Draft,
    DropReason,
    EndReason,
    Evidence,
    EvidenceLink,
    EvidenceNeeded,
    EvidenceNote,
    FailureNeeds,
    FailureNext,
    FailureTried,
    Gates,
    GoalId,
    GoalMode,
    Headline,
    HealthReason,
    Id,
    IfHappens,
    IfNoAnswerText,
    LatestCheckpointHeadline,
    Meanwhile,
    Name,
    Next,
    NotYetReason,
    Note,
    Number,
    Options,
    Outcome,
    PassageQuote,
    Plan,
    PlanId,
    PlanReadBack,
    Position,
    Prompt,
    Quote,
    Rationale,
    ReadBackLine,
    Reason,
    Remaining,
    RequestId,
    ResolutionText,
    ResultHeadline,
    RoundId,
    Sequence,
    SideEffects,
    SpaceId,
    StateReason,
    StoppedReason,
    TargetName,
    TaskId,
    TaskResultId,
    TenantId,
    Text,
    TextFolded,
    Title,
    Values,
    Verified,
    VerifiedItemId,
    Version,
    What,
    Why,
    Wording,
    Words,
}

#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
pub(super) enum RowKey {
    GoalTermCheck {
        goal_id: Uuid,
        version: i64,
        check_id: Uuid,
    },
    PlanItem {
        plan_id: Uuid,
        task_id: Uuid,
    },
    PlanMilestone {
        plan_id: Uuid,
        number: i64,
    },
    ProposalVersion {
        request_id: Uuid,
        version: i64,
    },
    RoundDecision {
        round_id: Uuid,
        position: i32,
    },
    RoundFound {
        round_id: Uuid,
        position: i32,
    },
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(super) enum DraftTarget {
    BudgetWords,
    CheckEvidenceNeeded(Uuid),
    CheckTargetName(Uuid),
    CheckWording(Uuid),
    Constraints,
    GateById(String),
    Outcome,
    Title,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(super) enum JsonTarget {
    AchievementEvidence {
        check_key: String,
        line_index: usize,
    },
    ApprovalValue(usize),
    GateById(String),
    GoalText,
    ProposalDraft(DraftTarget),
    RequestOption(usize),
    UpdateVerification(usize),
}

/// The replay payload records exact row identities, never the erased text.
#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct FieldRows {
    pub table: FieldTable,
    pub column: FieldColumn,
    #[builder(default = Vec::new())]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ids: Vec<Uuid>,
    #[builder(default = Vec::new())]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keys: Vec<RowKey>,
    #[builder(default = None)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<JsonTarget>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct SelectedField {
    pub rows: FieldRows,
    pub writer_person: Option<Uuid>,
    pub writer_agent: Option<Uuid>,
}

pub(super) async fn select_field(
    tx: &DatabaseTransaction,
    record: &OperatorRecord,
    field: &str,
) -> Result<SelectedField> {
    use FieldColumn as C;
    use FieldTable as T;
    if matches!(
        record.kind.as_str(),
        "goal" | "plan" | "round" | "update" | "request"
    ) {
        return select_goal_family_field(tx, record, field).await;
    }
    let (table, column, mut query) = catalogue(record, field)?;
    let versions = result_versions(tx, record, table).await?;
    if matches!(table, T::Outcome) {
        query.and_where(
            Expr::col(C::VerifiedItemId).in_subquery(verified_items(&[record.db_id], field)?),
        );
    }
    let row = tx.query_one(&query).await?.context("nothing to erase")?;
    let old: Option<String> = row.try_get("", &column.to_string())?;
    let old = old.filter(|s| !s.is_empty()).context("nothing to erase")?;
    if matches!(column, C::StateReason) {
        ensure!(
            row.try_get::<Option<String>>("", "state_reason_code")?
                .is_none(),
            "state_reason is a code, not erasable text"
        );
    }
    let (writer_person, writer_agent) = writer(tx, record, table, column, &row).await?;
    let mut ids = vec![row.try_get("", "id")?];
    if record.kind == "result" && !matches!(table, T::Verdict) && !versions.is_empty() {
        let earlier = earlier_versions(record.tenant_id, table, column, &versions, &old);
        ids.extend(
            tx.query_all(&earlier)
                .await?
                .into_iter()
                .map(|r| r.try_get::<Uuid>("", "id"))
                .collect::<Result<Vec<_>, _>>()?,
        );
    }
    ids.sort_unstable();
    ids.dedup();
    Ok(SelectedField {
        rows: FieldRows::builder()
            .table(table)
            .column(column)
            .ids(ids)
            .build(),
        writer_person,
        writer_agent,
    })
}

pub(super) async fn logical_field_rows(
    tx: &DatabaseTransaction,
    record: &OperatorRecord,
    field: &str,
) -> Result<Option<FieldRows>> {
    use FieldColumn as C;
    use FieldTable as T;
    if matches!(
        record.kind.as_str(),
        "goal" | "plan" | "round" | "update" | "request"
    ) {
        return Ok(None);
    }
    let (table, column, mut query) = catalogue(record, field)?;
    if !matches!(
        table,
        T::Decision | T::OpenNote | T::Verified | T::Outcome | T::Verdict
    ) {
        return Ok(None);
    }
    if matches!(table, T::Outcome) {
        query.and_where(
            Expr::col(C::VerifiedItemId).in_subquery(verified_items(&[record.db_id], field)?),
        );
    }
    let ids = tx
        .query_all(&query)
        .await?
        .into_iter()
        .map(|r| r.try_get::<Uuid>("", "id"))
        .collect::<Result<Vec<_>, _>>()?;
    Ok((!ids.is_empty()).then_some(
        FieldRows::builder()
            .table(table)
            .column(column)
            .ids(ids)
            .build(),
    ))
}

fn earlier_versions(
    tenant: Uuid,
    table: FieldTable,
    column: FieldColumn,
    versions: &[Uuid],
    old: &str,
) -> SelectStatement {
    use FieldColumn as C;
    use FieldTable as T;
    if matches!(table, T::Result) {
        let mut query = select(table, tenant);
        query.and_where(Expr::col(C::Id).is_in(versions.iter().copied()));
        return query;
    }
    // `versions` is already scoped to `tenant`, so omitting `tenant_id` seeks the result FK index.
    let mut query = Query::select().column(Asterisk).from(table).to_owned();
    if matches!(table, T::Outcome) {
        query.and_where(Expr::col(C::VerifiedItemId).in_subquery(all_verified_items(versions)));
    } else {
        query.and_where(Expr::col(C::TaskResultId).is_in(versions.iter().copied()));
    }
    query.and_where(Expr::col(column).eq(old));
    query
}

pub(super) async fn apply_rows(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    rows: &FieldRows,
    text: &str,
) -> Result<()> {
    if !rows.keys.is_empty() {
        apply_composite_key_rows(tx, tenant, rows, text).await?;
    }
    if rows.ids.is_empty() {
        return Ok(());
    }
    if matches!(
        (rows.table, rows.column),
        (FieldTable::GoalPeriod, FieldColumn::HealthReason)
    ) {
        return super::record_field_goal_copies::rewrite_period_health_reasons(
            tx, tenant, &rows.ids, text,
        )
        .await;
    }
    if let Some(target) = &rows.target {
        apply_json_id_rows(tx, tenant, rows, target, text).await?;
    } else {
        let mut query = Query::update();
        query
            .table(rows.table)
            .value(rows.column, text)
            .and_where(Expr::col(FieldColumn::TenantId).eq(tenant))
            .and_where(Expr::col(FieldColumn::Id).is_in(rows.ids.iter().copied()))
            .and_where(Expr::col(rows.column).is_not_null())
            .and_where(Expr::col(rows.column).ne(""));
        tx.execute(&query).await?;
    }
    refold_rows(tx, tenant, rows).await
}

async fn apply_json_id_rows(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    rows: &FieldRows,
    target: &JsonTarget,
    text: &str,
) -> Result<()> {
    let mut query = select(rows.table, tenant);
    query.and_where(Expr::col(FieldColumn::Id).is_in(rows.ids.iter().copied()));
    for row in tx.query_all(&query).await? {
        let id: Uuid = row.try_get("", "id")?;
        let Some(val) = row.try_get::<Option<Value>>("", &rows.column.to_string())? else {
            continue;
        };
        let Some(next) = rewrite_json_target(val, target, text)? else {
            continue;
        };
        tx.execute(
            Query::update()
                .table(rows.table)
                .value(rows.column, next)
                .and_where(Expr::col(FieldColumn::TenantId).eq(tenant))
                .and_where(Expr::col(FieldColumn::Id).eq(id)),
        )
        .await?;
    }
    Ok(())
}

async fn refold_rows(tx: &DatabaseTransaction, tenant: Uuid, rows: &FieldRows) -> Result<()> {
    use FieldColumn as C;
    if matches!(rows.table, FieldTable::Request) {
        let reqs = request::Entity::find()
            .filter(request::Column::TenantId.eq(tenant))
            .filter(request::Column::Id.is_in(rows.ids.iter().copied()))
            .all(tx)
            .await?;
        for req in reqs {
            let mut active = req.into_active_model();
            active.text_folded = Set(folded_request_text(&active));
            active.update(tx).await?;
        }
        return Ok(());
    }
    let columns = folded_columns(rows.table);
    if columns.is_empty() {
        return Ok(());
    }
    let mut query = select(rows.table, tenant);
    query.and_where(Expr::col(C::Id).is_in(rows.ids.iter().copied()));
    // Each row has distinct remaining fields; compute its folded value after the bulk rewrite.
    for row in tx.query_all(&query).await? {
        let fields = columns
            .iter()
            .map(|c| row.try_get::<Option<String>>("", &c.to_string()))
            .collect::<Result<Vec<_>, _>>()?;
        let folded = folded_text(fields.iter().map(Option::as_deref));
        tx.execute(
            Query::update()
                .table(rows.table)
                .value(C::TextFolded, folded)
                .and_where(Expr::col(C::Id).eq(row.try_get::<Uuid>("", "id")?)),
        )
        .await?;
    }
    Ok(())
}

fn catalogue(
    record: &OperatorRecord,
    field: &str,
) -> Result<(FieldTable, FieldColumn, SelectStatement)> {
    use FieldColumn as C;
    use FieldTable as T;
    let (table, name, number) = catalogue_entry(record, field)?;
    let column = match (table, name) {
        (T::Task, "tried") => C::FailureTried,
        (T::Task, "needs") => C::FailureNeeds,
        (T::Task, "next") => C::FailureNext,
        (T::Suggestion, "reason") => C::DeclineReason,
        (_, "title") => return task_title(record),
        _ => column_named(name)?,
    };
    let mut query = select(table, record.tenant_id);
    let parent = match table {
        T::Task | T::Checkpoint | T::Result => C::Id,
        T::Suggestion => C::TaskId,
        _ => C::TaskResultId,
    };
    if !matches!(table, T::Outcome) {
        query.and_where(Expr::col(parent).eq(record.db_id));
    }
    if matches!(table, T::Suggestion) {
        query.and_where(Expr::col(C::SpaceId).eq(record.space_id));
    }
    if let Some(number) = number {
        query.and_where(
            Expr::col(if matches!(table, T::Outcome | T::Verdict) {
                C::Sequence
            } else {
                C::Number
            })
            .eq(number),
        );
    }
    Ok((table, column, query))
}

fn catalogue_entry<'a>(
    record: &OperatorRecord,
    field: &'a str,
) -> Result<(FieldTable, &'a str, Option<i64>)> {
    use FieldTable as T;
    let parts: Vec<_> = field.split('.').collect();
    let entry = match (record.kind.as_str(), parts.as_slice()) {
        ("task", ["suggestions", n, field @ ("words" | "reason")]) => {
            (T::Suggestion, *field, Some(parse_number(n)?))
        }
        ("task", ["failure", field @ ("tried" | "needs" | "next")]) => (T::Task, *field, None),
        (
            "task",
            [field @ ("title" | "brief" | "state_reason" | "side_effects" | "cancel_words")],
        ) => (T::Task, *field, None),
        ("checkpoint", [field @ ("headline" | "body")]) => (T::Checkpoint, *field, None),
        ("result", [field @ ("headline" | "next" | "confidence_reason")]) => {
            (T::Result, *field, None)
        }
        (
            "result",
            [
                "decisions",
                n,
                field @ ("choice" | "reason" | "alternatives_ruled_out" | "dead_ends"),
            ],
        ) => (T::Decision, *field, Some(parse_number(n)?)),
        (
            "result",
            [
                "open_notes",
                n,
                field @ ("text" | "if_happens" | "passage_quote"),
            ],
        ) => (T::OpenNote, *field, Some(parse_number(n)?)),
        ("result", ["verified", n, field @ ("what" | "evidence")]) => {
            (T::Verified, *field, Some(parse_number(n)?))
        }
        ("result", ["verified", _, "outcomes", n, field @ ("note" | "evidence")]) => {
            (T::Outcome, *field, Some(parse_number(n)?))
        }
        ("result", ["verdicts", n, "reason"]) => (T::Verdict, "reason", Some(parse_number(n)?)),
        _ => bail!("unknown field; fields: {}", fields_for(&record.kind)),
    };
    Ok(entry)
}

fn fields_for(kind: &str) -> &'static str {
    match kind {
        "task" => {
            "title, brief, state_reason, failure.tried, failure.needs, failure.next, side_effects, cancel_words, suggestions.<n>.words, suggestions.<n>.reason"
        }
        "checkpoint" => "headline, body",
        _ => {
            "headline, next, confidence_reason, decisions.<n>.{choice,reason,alternatives_ruled_out,dead_ends}, open_notes.<n>.{text,if_happens,passage_quote}, verified.<n>.{what,evidence}, verified.<n>.outcomes.<m>.{note,evidence}, verdicts.<n>.reason"
        }
    }
}

fn column_named(name: &str) -> Result<FieldColumn> {
    use FieldColumn as C;
    Ok(match name {
        "alternatives_ruled_out" => C::AlternativesRuledOut,
        "body" => C::Body,
        "brief" => C::Brief,
        "cancel_words" => C::CancelWords,
        "choice" => C::Choice,
        "confidence_reason" => C::ConfidenceReason,
        "dead_ends" => C::DeadEnds,
        "evidence" => C::Evidence,
        "headline" => C::Headline,
        "if_happens" => C::IfHappens,
        "next" => C::Next,
        "note" => C::Note,
        "passage_quote" => C::PassageQuote,
        "reason" => C::Reason,
        "side_effects" => C::SideEffects,
        "state_reason" => C::StateReason,
        "text" => C::Text,
        "what" => C::What,
        "words" => C::Words,
        _ => bail!("unknown field"),
    })
}

pub(super) fn select(table: FieldTable, tenant: Uuid) -> SelectStatement {
    Query::select()
        .column(Asterisk)
        .from(table)
        .and_where(Expr::col(FieldColumn::TenantId).eq(tenant))
        .to_owned()
}

pub(super) fn parse_number(n: &str) -> Result<i64> {
    let n: i64 = n.parse().context("list number must be positive")?;
    ensure!(n > 0, "list number must be positive");
    Ok(n)
}

async fn result_versions(
    tx: &DatabaseTransaction,
    record: &OperatorRecord,
    table: FieldTable,
) -> Result<Vec<Uuid>> {
    use FieldColumn as C;
    if record.kind != "result" {
        return Ok(Vec::new());
    }
    let mut query = select(FieldTable::Result, record.tenant_id);
    query.and_where(Expr::col(C::Id).eq(record.db_id));
    let row = tx.query_one(&query).await?.context("record not found")?;
    let version: i64 = row.try_get("", "version")?;
    let checkpoint_id: Option<Uuid> = row.try_get("", "checkpoint_id")?;
    let created_at: DateTimeWithTimeZone = row.try_get("", "created_at")?;
    let include_self = matches!(table, FieldTable::Result);

    if version == 0 {
        return version_zero_results(tx, record, checkpoint_id, include_self).await;
    }

    let mut ids = submitted_results(
        tx,
        record,
        SubmittedBound::UpToVersion {
            version,
            include_self,
        },
    )
    .await?;
    let snapshot_cps: Vec<Uuid> = checkpoint::Entity::find()
        .select_only()
        .column(checkpoint::Column::Id)
        .filter(checkpoint::Column::TenantId.eq(record.tenant_id))
        .filter(checkpoint::Column::TaskId.eq(record.outermost_id))
        .filter(checkpoint::Column::CreatedAt.lte(created_at))
        .into_tuple()
        .all(tx)
        .await?;
    if !snapshot_cps.is_empty() {
        ids.extend(checkpoint_snapshot_results(tx, record, &snapshot_cps).await?);
    }
    Ok(ids)
}

enum SubmittedBound {
    All,
    BeforeTime(DateTimeWithTimeZone),
    UpToVersion { version: i64, include_self: bool },
}

async fn version_zero_results(
    tx: &DatabaseTransaction,
    record: &OperatorRecord,
    checkpoint_id: Option<Uuid>,
    include_self: bool,
) -> Result<Vec<Uuid>> {
    use FieldColumn as C;
    if let Some(cp_id) = checkpoint_id {
        let cp = checkpoint::Entity::find_by_id(cp_id)
            .one(tx)
            .await?
            .context("checkpoint not found")?;
        let mut cps_query = checkpoint::Entity::find()
            .select_only()
            .column(checkpoint::Column::Id)
            .filter(checkpoint::Column::TenantId.eq(record.tenant_id))
            .filter(checkpoint::Column::TaskId.eq(record.outermost_id));
        cps_query = if include_self {
            cps_query.filter(checkpoint::Column::Chapter.lte(cp.chapter))
        } else {
            cps_query.filter(checkpoint::Column::Chapter.lt(cp.chapter))
        };
        let cps: Vec<Uuid> = cps_query.into_tuple().all(tx).await?;
        let mut ids = checkpoint_snapshot_results(tx, record, &cps).await?;
        ids.extend(submitted_results(tx, record, SubmittedBound::BeforeTime(cp.created_at)).await?);
        return Ok(ids);
    }
    let mut query = select(FieldTable::Result, record.tenant_id);
    query
        .and_where(Expr::col(C::TaskId).eq(record.outermost_id))
        .and_where(Expr::col(C::Version).eq(0));
    if !include_self {
        query.and_where(Expr::col(C::CheckpointId).is_not_null());
    }
    let mut ids: Vec<Uuid> = tx
        .query_all(&query)
        .await?
        .into_iter()
        .map(|r| r.try_get("", "id"))
        .collect::<Result<_, _>>()?;
    ids.extend(submitted_results(tx, record, SubmittedBound::All).await?);
    Ok(ids)
}

async fn submitted_results(
    tx: &DatabaseTransaction,
    record: &OperatorRecord,
    bound: SubmittedBound,
) -> Result<Vec<Uuid>> {
    use FieldColumn as C;
    let mut query = select(FieldTable::Result, record.tenant_id);
    query
        .and_where(Expr::col(C::TaskId).eq(record.outermost_id))
        .and_where(Expr::col(C::Version).gt(0))
        .and_where(Expr::col(C::CheckpointId).is_null());
    match bound {
        SubmittedBound::UpToVersion {
            version,
            include_self,
        } => {
            query.and_where(if include_self {
                Expr::col(C::Version).lte(version)
            } else {
                Expr::col(C::Version).lt(version)
            });
        }
        SubmittedBound::BeforeTime(at) => {
            query.and_where(Expr::col(C::CreatedAt).lt(at));
        }
        SubmittedBound::All => {}
    }
    Ok(tx
        .query_all(&query)
        .await?
        .into_iter()
        .map(|r| r.try_get("", "id"))
        .collect::<Result<_, _>>()?)
}

async fn checkpoint_snapshot_results(
    tx: &DatabaseTransaction,
    record: &OperatorRecord,
    checkpoint_ids: &[Uuid],
) -> Result<Vec<Uuid>> {
    use FieldColumn as C;
    if checkpoint_ids.is_empty() {
        return Ok(Vec::new());
    }
    let mut query = select(FieldTable::Result, record.tenant_id);
    query
        .and_where(Expr::col(C::TaskId).eq(record.outermost_id))
        .and_where(Expr::col(C::Version).eq(0))
        .and_where(Expr::col(C::CheckpointId).is_in(checkpoint_ids.iter().copied()));
    Ok(tx
        .query_all(&query)
        .await?
        .into_iter()
        .map(|r| r.try_get("", "id"))
        .collect::<Result<_, _>>()?)
}

fn all_verified_items(results: &[Uuid]) -> SelectStatement {
    Query::select()
        .column(FieldColumn::Id)
        .from(FieldTable::Verified)
        .and_where(Expr::col(FieldColumn::TaskResultId).is_in(results.iter().copied()))
        .to_owned()
}

fn verified_items(results: &[Uuid], field: &str) -> Result<SelectStatement> {
    let n = field
        .split('.')
        .nth(1)
        .context("missing verified item number")?;
    let mut query = all_verified_items(results);
    query.and_where(Expr::col(FieldColumn::Number).eq(parse_number(n)?));
    Ok(query)
}

async fn writer(
    tx: &DatabaseTransaction,
    record: &OperatorRecord,
    table: FieldTable,
    column: FieldColumn,
    row: &QueryResult,
) -> Result<(Option<Uuid>, Option<Uuid>)> {
    use FieldTable as T;
    match table {
        T::Checkpoint => Ok((None, row.try_get("", "agent_id")?)),
        T::Suggestion => {
            if matches!(column, FieldColumn::DeclineReason) {
                let agent = row
                    .try_get::<Option<Uuid>>("", "answering_agent_id")?
                    .or(row.try_get("", "recipient_agent_id")?);
                Ok((None, agent))
            } else {
                Ok((row.try_get("", "author_person_id")?, None))
            }
        }
        T::Verdict => Ok((row.try_get("", "decided_by")?, None)),
        T::Outcome | T::Result => Ok((row.try_get("", "person_id")?, row.try_get("", "agent_id")?)),
        T::Task => {
            let (person_col, agent_col) = match column {
                FieldColumn::Brief => ("planner_person_id", "planner_agent_id"),
                FieldColumn::Title => ("title_person_id", "title_agent_id"),
                _ => ("state_changed_by", "state_changed_agent_id"),
            };
            let agent: Option<Uuid> = row.try_get("", agent_col)?;
            let person: Option<Uuid> = row.try_get("", person_col)?;
            if agent.is_some() || person.is_some() {
                return Ok((person, agent));
            }
            Ok((row.try_get("", "person_id")?, row.try_get("", "agent_id")?))
        }
        _ => {
            let mut query = select(T::Result, record.tenant_id);
            query.and_where(Expr::col(FieldColumn::Id).eq(record.db_id));
            let row = tx.query_one(&query).await?.context("record not found")?;
            Ok((row.try_get("", "person_id")?, row.try_get("", "agent_id")?))
        }
    }
}

fn folded_columns(table: FieldTable) -> &'static [FieldColumn] {
    use FieldColumn as C;
    match table {
        FieldTable::Task => &[C::Title, C::ResultHeadline],
        FieldTable::Request => &[C::Prompt],
        FieldTable::Result => &[C::Headline, C::Next, C::ConfidenceReason],
        FieldTable::Decision => &[C::Choice, C::Reason, C::AlternativesRuledOut, C::DeadEnds],
        FieldTable::OpenNote => &[C::Text, C::IfHappens],
        FieldTable::Verified => &[C::What, C::Evidence],
        _ => &[],
    }
}

fn task_title(record: &OperatorRecord) -> Result<(FieldTable, FieldColumn, SelectStatement)> {
    let mut query = select(FieldTable::Task, record.tenant_id);
    query.and_where(Expr::col(FieldColumn::Id).eq(record.db_id));
    Ok((FieldTable::Task, FieldColumn::Title, query))
}
