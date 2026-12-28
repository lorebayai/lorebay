use std::collections::BTreeMap;

use chrono::{DateTime, TimeDelta, Utc};
use lorebay_http::ApiTime;
use lorebay_messages::{Value as MessageValue, message};
use sea_orm::Set;
use serde::{Deserialize, Serialize};
use serde_json::json;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::change::{goal_key, require_state};
use super::confirmation::ConfirmationColumns;
use super::findings::readable_goal;
use super::health;
use super::input::{clean, clean_form, invalid};
use super::pursuit::{enter, latest_row, update_goal};
use super::{GoalError, PursuitTarget};
use crate::LibraryState;
use crate::domain::id::primary_key;
use crate::domain::stored::require_stored_id;
use crate::entity::{space_goal, space_goal_spend_report, space_goal_terms};
use crate::operation::object_refs;
use crate::repository::{GoalSpendReportRepository, GoalTermsRepository, TaskRepository};
use crate::{CallTarget, Caller, SPEND_REPORT_ADDED, TargetKind, Write, WriteOperation, messages};

// All writers compare budget amounts at six decimal places.
pub(in crate::domain) const AMOUNT_PRECISION: f64 = 1_000_000.0;
// Freshness shown in the agent spending series.
pub(in crate::domain) const SPEND_REPORT_COVERAGE: chrono::TimeDelta = chrono::TimeDelta::days(2);
// A future figure must not mask later reports across servers with different clocks.
const MAX_REPORT_SKEW: TimeDelta = TimeDelta::minutes(5);

/// The agent's cumulative spending on this goal, with its basis and time.
#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub struct SpendInput {
    /// A finite cumulative amount, at least zero.
    #[builder(default = None)]
    pub amount: Option<f64>,
    /// The reported unit; new units use the configured length and units match without case.
    #[builder(default = None)]
    pub unit: Option<String>,
    /// One of metered, estimated or subscription_share.
    #[builder(default = None)]
    pub basis: Option<String>,
    /// When this cumulative amount applies, in RFC 3339.
    #[builder(default = None)]
    pub as_of: Option<String>,
}

/// The identity and accepted time of an immutable report.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RecordedSpendReport {
    /// The report's stable identifier.
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    /// The reporting agent's cumulative amount.
    pub amount: f64,
    /// The unit supplied by the reporter.
    pub unit: String,
    /// The basis supplied by the reporter.
    pub basis: String,
    /// The accepted time in RFC 3339 UTC.
    pub as_of: ApiTime,
}

#[derive(Clone, Copy)]
pub(in crate::domain) enum SpendSource {
    Checkpoint(Uuid),
    Round(Uuid),
    Standalone,
    Task,
    Update,
}

/// Records cumulative spending from an agent pursuing or holding work on the goal.
pub async fn add_spend_report(
    write: &mut Write<'_>,
    caller: &Caller,
    target: PursuitTarget<'_>,
    input: SpendInput,
) -> Result<RecordedSpendReport, GoalError> {
    let (_, row) = enter(write, caller, target, WriteOperation::AddSpendReport).await?;
    Ok(
        record(write, caller, (&row, None), input, SpendSource::Standalone)
            .await?
            .0,
    )
}

/// Reads the original report when a keyed write is repeated.
pub async fn read_spend_report(
    state: &LibraryState,
    caller: &Caller,
    goal: &str,
    id: Uuid,
) -> Result<RecordedSpendReport, GoalError> {
    state
        .run_read(
            caller,
            "get_goal",
            CallTarget::Object(TargetKind::Goal, goal),
            async |handle| {
                let (goal, _) = readable_goal(handle, caller, goal).await?;
                let report = GoalSpendReportRepository::builder()
                    .connection(handle.transaction())
                    .build()
                    .by_id(id)
                    .await?
                    .filter(|row| row.goal_id == goal.id)
                    .ok_or(GoalError::NotFound)?;
                Ok(recorded(report))
            },
        )
        .await
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(in crate::domain) struct PendingSpend {
    report: space_goal_spend_report::Model,
    passed_budget: bool,
}

pub(super) async fn record(
    write: &mut Write<'_>,
    caller: &Caller,
    (goal, columns): (&space_goal::Model, Option<ConfirmationColumns>),
    input: SpendInput,
    source: SpendSource,
) -> Result<(RecordedSpendReport, space_goal::Model), GoalError> {
    let pending = add(write, caller, goal, input, source).await?;
    let latest = latest_row(write, goal.id).await?;
    let now = health::now(write)?;
    let updated = match columns {
        Some(columns) => {
            let (facts, active) = columns.apply(goal);
            super::pursuit::apply_health(write, (goal, active, &facts), latest.as_ref(), now)
                .await?
        }
        None => update_goal(write, goal, latest.as_ref(), now).await?,
    };
    let report = announce(write, caller, (goal, &updated), pending)?;
    Ok((report, updated))
}

async fn add(
    write: &mut Write<'_>,
    caller: &Caller,
    goal: &space_goal::Model,
    input: SpendInput,
    source: SpendSource,
) -> Result<PendingSpend, GoalError> {
    check_reporter(write, caller, goal).await?;
    require_state(write, goal).await?;
    let now = health::now(write)?;
    let terms = GoalTermsRepository::builder()
        .connection(write.transaction())
        .build()
        .at_version(goal.id, goal.terms_version)
        .await?
        .ok_or(GoalError::NotFound)?;
    let input = validate(
        input,
        now,
        write.state().settings().core.texts.unit,
        terms.budget_unit.as_deref(),
    )
    .map_err(|error| prefixed(error, source))?;
    let before = budget_total(write, &terms).await?;
    let report = insert(write, caller, goal, input, source).await?;
    let after = budget_total(write, &terms).await?;
    let passed = before
        .zip(after)
        .is_some_and(|((budget, before), (_, after))| {
            !over_budget(before, budget) && over_budget(after, budget)
        });
    Ok(PendingSpend {
        report,
        passed_budget: passed,
    })
}

pub(in crate::domain) fn announce(
    write: &mut Write<'_>,
    caller: &Caller,
    (goal, updated): (&space_goal::Model, &space_goal::Model),
    pending: PendingSpend,
) -> Result<RecordedSpendReport, GoalError> {
    let PendingSpend {
        report,
        passed_budget: passed,
    } = pending;
    write.record_kind_metadata(
        write
            .current_operation()
            .ok_or_else(|| anyhow::anyhow!("Missing spend operation"))?,
        SPEND_REPORT_ADDED,
        &caller.tenant_id,
        (
            vec![object_refs("goal", goal.id, Some(goal.space_id))],
            BTreeMap::from([
                ("report_id".into(), json!(report.id)),
                ("passed_budget".into(), json!(passed)),
                (
                    "health_changed".into(),
                    json!(goal.health != updated.health),
                ),
            ]),
        ),
    );
    Ok(recorded(report))
}

pub(super) fn over_budget(total: f64, budget: f64) -> bool {
    (total * AMOUNT_PRECISION).round() > (budget * AMOUNT_PRECISION).round()
}

async fn check_reporter(
    write: &Write<'_>,
    caller: &Caller,
    goal: &space_goal::Model,
) -> Result<(), GoalError> {
    if let Some(agent) = caller.agent_id() {
        let pursuit = latest_row(write, goal.id).await?;
        if pursuit.is_some_and(|row| row.agent_id == agent && row.ended_at.is_none()) {
            return Ok(());
        }
        if TaskRepository::builder()
            .connection(write.transaction())
            .build()
            .open_under_goal(goal.id)
            .await?
            .iter()
            .any(|task| {
                task.holder == Some(agent) && matches!(task.state.as_str(), "working" | "waiting")
            })
        {
            return Ok(());
        }
    }
    Err(GoalError::NotJoined(message!(
        messages,
        "goal-spend-not-joined",
        goal = MessageValue::Text(goal_key(goal))
    )))
}

fn validate(
    mut input: SpendInput,
    now: DateTime<Utc>,
    unit_limit: usize,
    budget_unit: Option<&str>,
) -> Result<SpendInput, GoalError> {
    for (field, missing) in [
        ("amount", input.amount.is_none()),
        ("unit", input.unit.is_none()),
        ("basis", input.basis.is_none()),
        ("as_of", input.as_of.is_none()),
    ] {
        if missing {
            return Err(invalid(
                field,
                message!(
                    messages,
                    "goal-spend-required",
                    field = MessageValue::Text(field.into())
                ),
            ));
        }
    }
    if !input.amount.is_some_and(|n| n.is_finite() && n >= 0.0) {
        return Err(invalid("amount", message!(messages, "goal-spend-amount")));
    }
    if let Some(unit) = &mut input.unit {
        clean_form(unit, "unit")?;
        if budget_unit.is_none_or(|stored| unit.to_lowercase() != stored.to_lowercase()) {
            clean(unit, "unit", unit_limit)?;
        }
    }
    if !matches!(
        input.basis.as_deref(),
        Some("metered" | "estimated" | "subscription_share")
    ) {
        return Err(invalid("basis", message!(messages, "goal-spend-basis")));
    }
    let as_of = input
        .as_of
        .as_deref()
        .and_then(|at| DateTime::parse_from_rfc3339(at).ok())
        .filter(|at| *at <= now + MAX_REPORT_SKEW)
        .ok_or_else(|| invalid("as_of", message!(messages, "goal-spend-time")))?;
    input.as_of = Some(as_of.with_timezone(&Utc).min(now).to_rfc3339());
    Ok(input)
}

fn prefixed(error: GoalError, source: SpendSource) -> GoalError {
    match (error, source) {
        (
            GoalError::Validation { field, detail },
            SpendSource::Checkpoint(_)
            | SpendSource::Round(_)
            | SpendSource::Task
            | SpendSource::Update,
        ) => GoalError::Validation {
            field: format!("spend.{field}"),
            detail,
        },
        (error, _) => error,
    }
}

async fn budget_total(
    write: &Write<'_>,
    terms: &space_goal_terms::Model,
) -> Result<Option<(f64, f64)>, GoalError> {
    let Some((budget, unit)) = terms.budget_amount.zip(terms.budget_unit.as_deref()) else {
        return Ok(None);
    };
    let totals = GoalSpendReportRepository::builder()
        .connection(write.transaction())
        .build()
        .totals(terms.tenant_id, &[terms.goal_id])
        .await?;
    let unit_key = unit.to_lowercase();
    Ok(Some((
        budget,
        totals
            .into_iter()
            .find(|(_, u, _)| u == &unit_key)
            .map_or(0.0, |(_, _, n)| n),
    )))
}

async fn insert(
    write: &Write<'_>,
    caller: &Caller,
    goal: &space_goal::Model,
    input: SpendInput,
    source: SpendSource,
) -> Result<space_goal_spend_report::Model, GoalError> {
    let unit = input
        .unit
        .ok_or_else(|| anyhow::anyhow!("Missing validated unit"))?;
    Ok(GoalSpendReportRepository::builder()
        .connection(write.transaction())
        .build()
        .insert(space_goal_spend_report::ActiveModel {
            id: Set(primary_key()),
            tenant_id: Set(goal.tenant_id),
            space_id: Set(goal.space_id),
            goal_id: Set(goal.id),
            agent_id: Set(require_stored_id(caller.agent()?)?),
            sponsor_person_id: Set(require_stored_id(caller.person_id())?),
            amount: Set(input
                .amount
                .ok_or_else(|| anyhow::anyhow!("Missing validated amount"))?),
            unit_key: Set(unit.to_lowercase()),
            unit: Set(unit),
            basis: Set(input
                .basis
                .ok_or_else(|| anyhow::anyhow!("Missing validated basis"))?),
            as_of: Set(DateTime::parse_from_rfc3339(
                input
                    .as_of
                    .as_deref()
                    .ok_or_else(|| anyhow::anyhow!("Missing validated time"))?,
            )
            .map_err(anyhow::Error::from)?),
            round_id: Set(if let SpendSource::Round(id) = source {
                Some(id)
            } else {
                None
            }),
            checkpoint_id: Set(if let SpendSource::Checkpoint(id) = source {
                Some(id)
            } else {
                None
            }),
            created_at: Set(health::now(write)?.fixed_offset()),
        })
        .await?)
}

fn recorded(row: space_goal_spend_report::Model) -> RecordedSpendReport {
    RecordedSpendReport {
        id: row.id,
        amount: row.amount,
        unit: row.unit,
        basis: row.basis,
        as_of: super::words::api_time(row.as_of),
    }
}

pub(in crate::domain) async fn record_task_spend(
    write: &mut Write<'_>,
    caller: &Caller,
    goal: Option<&space_goal::Model>,
    input: Option<SpendInput>,
    source: SpendSource,
) -> Result<Option<PendingSpend>, crate::TaskError> {
    let Some(input) = input else {
        return Ok(None);
    };
    let goal = goal.ok_or_else(|| crate::TaskError::Validation {
        field: "spend",
        code: "invalid",
        detail: message!(messages, "goal-spend-task-no-goal"),
    })?;
    Ok(Some(add(write, caller, goal, input, source).await?))
}

pub(in crate::domain) async fn finish_task_spend(
    write: &mut Write<'_>,
    caller: &Caller,
    goal: Option<&space_goal::Model>,
    pending: Option<PendingSpend>,
) -> Result<(), GoalError> {
    if let Some(goal) = goal {
        let latest = latest_row(write, goal.id).await?;
        let updated = update_goal(write, goal, latest.as_ref(), health::now(write)?).await?;
        if let Some(pending) = pending {
            announce(write, caller, (goal, &updated), pending)?;
        }
    }
    Ok(())
}
