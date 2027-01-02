use std::collections::{BTreeMap, HashMap, HashSet};
use std::slice::from_ref;

use chrono::{DateTime, Utc};
use lorebay_http::ApiTime;
use lorebay_messages::{Value as MessageValue, message};
use sea_orm::DatabaseTransaction;
use serde::Serialize;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::periods::{StandingClock, standing_clocks};
use super::spend::{period_reports, unsplit_start};
use super::spend_words::amount;
use super::{GoalAmount, GoalError, GoalSpend};
use crate::entity::{space_goal, space_goal_period, space_goal_spend_report, space_goal_terms};
use crate::messages;
use crate::repository::GoalSpendReportRepository;

// The standing-goal contract exposes the last eight settled periods.
const PERIODS_SHOWN: usize = 8;

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalStanding {
    pub period: String,
    /// The open period of an active goal.
    pub current: Option<GoalStandingCurrent>,
    /// Up to eight settled periods, newest first.
    pub periods: Vec<GoalStandingPeriod>,
    /// How many settled periods held.
    pub held: String,
    /// Total settled periods that held across the full standing run.
    pub held_count: i64,
    /// Total settled periods across the full standing run.
    pub settled_count: i64,
    pub burn_rate: Option<String>,
    /// Reported current spend as a percentage of the period's elapsed budget pace, or null.
    #[schema(required = true)]
    #[builder(default = None)]
    pub burn_rate_percent: Option<i64>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalStandingCurrent {
    pub number: i64,
    pub starts_at: ApiTime,
    pub due_at: ApiTime,
    /// The IANA time zone whose days bound the period.
    pub zone: String,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalStandingPeriod {
    pub number: i64,
    pub label: String,
    pub starts_at: ApiTime,
    pub due_at: ApiTime,
    /// The IANA time zone whose days bound the period.
    pub zone: String,
    pub result: String,
    pub spend: String,
    /// Reported per-period spending totals grouped by unit.
    pub spend_amounts: Vec<GoalAmount>,
    /// Whether reported split spend in the period's budget unit exceeds its budget, or null.
    #[schema(required = true)]
    #[builder(default = None)]
    pub over_budget: Option<bool>,
}

pub(super) async fn reads(
    tx: &DatabaseTransaction,
    goals: &[space_goal::Model],
    spends: &HashMap<Uuid, GoalSpend>,
    now: DateTime<Utc>,
) -> Result<HashMap<Uuid, GoalStanding>, GoalError> {
    let Some(first) = goals.first() else {
        return Ok(HashMap::new());
    };
    let ids: Vec<_> = goals.iter().map(|g| g.id).collect();
    let clocks = standing_clocks(tx, &ids, now).await?;
    if clocks.is_empty() {
        return Ok(HashMap::new());
    }
    let reports = GoalSpendReportRepository::builder()
        .connection(tx)
        .build()
        .period_reports(first.tenant_id, &ids, None)
        .await?;
    let active = goals
        .iter()
        .filter(|g| g.state == "active")
        .map(|g| g.id)
        .collect();
    assemble_standing(clocks, &active, spends, &reports, now)
}

pub(super) fn read_cached(
    cache: &super::cache::GoalCache,
    row: &space_goal::Model,
    spend: &GoalSpend,
) -> Result<Option<GoalStanding>, GoalError> {
    let now = cache.read_time;
    let Some(clock) = cache.standing_clock_at(now) else {
        return Ok(None);
    };
    let clocks = HashMap::from([(row.id, clock)]);
    let spends = HashMap::from([(row.id, spend.clone())]);
    let reports: Vec<_> = cache
        .spend_reports
        .iter()
        .filter(|r| r.period_number.is_some())
        .cloned()
        .collect();
    let active = HashSet::from_iter((row.state == "active").then_some(row.id));
    Ok(assemble_standing(clocks, &active, &spends, &reports, now)?.remove(&row.id))
}

fn assemble_standing(
    clocks: HashMap<Uuid, StandingClock>,
    active: &HashSet<Uuid>,
    spends: &HashMap<Uuid, GoalSpend>,
    reports: &[space_goal_spend_report::Model],
    now: DateTime<Utc>,
) -> Result<HashMap<Uuid, GoalStanding>, GoalError> {
    clocks
        .into_iter()
        .map(|(id, clock)| {
            let settled: Vec<_> = clock.rows.iter().filter(|p| p.result.is_some()).collect();
            let held_count = i64::try_from(
                settled
                    .iter()
                    .filter(|p| p.result.as_deref() == Some("held"))
                    .count(),
            )
            .map_err(anyhow::Error::from)?;
            let settled_count = i64::try_from(settled.len()).map_err(anyhow::Error::from)?;
            let periods = settled
                .iter()
                .rev()
                .take(PERIODS_SHOWN)
                .map(|p| period(&clock, p, reports))
                .collect::<Result<_, _>>()?;
            let (burn_rate, burn_rate_percent) = spends
                .get(&id)
                .map_or((None, None), |s| burn_rate(&clock, s, now, reports));
            // A posted update closes a period's `outcome` early; it stays open until it has a result.
            let open = active.contains(&id)
                && clock.current.result.is_none()
                && clock.current.outcome.as_deref() != Some("ended");
            Ok((
                id,
                GoalStanding {
                    period: clock.period.clone(),
                    current: open.then(|| current(&clock)),
                    periods,
                    held: message!(
                        messages,
                        "goal-standing-held",
                        held = MessageValue::Count(held_count),
                        total = MessageValue::Count(settled_count)
                    )
                    .english(),
                    held_count,
                    settled_count,
                    burn_rate,
                    burn_rate_percent,
                },
            ))
        })
        .collect()
}

fn current(clock: &StandingClock) -> GoalStandingCurrent {
    let row = &clock.current;
    GoalStandingCurrent {
        number: clock.number(row),
        starts_at: super::words::api_time(row.starts_at),
        due_at: super::words::api_time(row.due_at),
        zone: row.zone.clone(),
    }
}

pub(super) fn label(period: &str, number: i64) -> String {
    message!(
        messages,
        "goal-standing-label",
        period = MessageValue::Text(period.into()),
        number = MessageValue::Count(number)
    )
    .english()
}

pub(super) fn unsplit_words(
    reports: &[space_goal_spend_report::Model],
    report: &space_goal_spend_report::Model,
    period: &str,
) -> String {
    message!(
        messages,
        "goal-standing-unsplit",
        amount = MessageValue::Text(amount(report.unsplit_amount.unwrap_or(0.0), &report.unit)),
        from = MessageValue::Text(label(period, unsplit_start(reports, report))),
        to = MessageValue::Text(label(period, report.period_number.unwrap_or(1))),
        date = MessageValue::Text(report.as_of.format("%b %-d").to_string())
    )
    .english()
}

pub(super) fn sum_amounts<'a>(
    reports: impl Iterator<Item = &'a space_goal_spend_report::Model>,
) -> Vec<GoalAmount> {
    let mut totals: BTreeMap<String, GoalAmount> = BTreeMap::new();
    for row in reports {
        totals
            .entry(row.unit_key.clone())
            .or_insert_with(|| GoalAmount {
                amount: 0.0,
                unit: row.unit.clone(),
            })
            .amount += row.amount;
    }
    totals.into_values().collect()
}

pub(super) fn period_spend_amounts(reports: &[space_goal_spend_report::Model]) -> Vec<GoalAmount> {
    sum_amounts(reports.iter().filter(|r| r.period_amount.is_some()))
}

pub(super) fn period_over_budget(
    amounts: &[GoalAmount],
    terms: Option<&space_goal_terms::Model>,
) -> Option<bool> {
    let terms = terms?;
    let (budget, unit) = terms.budget_amount.zip(terms.budget_unit.as_deref())?;
    let unit_key = unit.to_lowercase();
    let total = amounts
        .iter()
        .find(|a| a.unit.to_lowercase() == unit_key)?
        .amount;
    Some(super::spend::over_budget(total, budget))
}

fn period(
    clock: &StandingClock,
    row: &space_goal_period::Model,
    reports: &[space_goal_spend_report::Model],
) -> Result<GoalStandingPeriod, GoalError> {
    let number = clock.number(row);
    let amounts = period_reports(reports, row.goal_id, number);
    let spend_amounts = period_spend_amounts(&amounts);
    let mut words: Vec<_> = spend_amounts
        .iter()
        .map(|a| amount(a.amount, &a.unit))
        .collect();
    words.extend(
        amounts
            .iter()
            .filter(|r| r.unsplit_amount.is_some())
            .map(|r| unsplit_words(reports, r, &clock.period)),
    );
    let mut name = label(&clock.period, number);
    if row.outcome.as_deref() == Some("skipped") {
        name = message!(
            messages,
            "goal-standing-no-report",
            label = MessageValue::Text(name)
        )
        .english();
    }
    name = message!(
        messages,
        "goal-standing-dates",
        label = MessageValue::Text(name),
        from = MessageValue::Text(super::update_reads::date_in_zone(row.starts_at, &row.zone)?),
        to = MessageValue::Text(super::update_reads::date_in_zone(row.due_at, &row.zone)?)
    )
    .english();
    let over_budget = period_over_budget(&spend_amounts, clock.terms_at(row.due_at));
    Ok(GoalStandingPeriod {
        number,
        label: name,
        starts_at: super::words::api_time(row.starts_at),
        due_at: super::words::api_time(row.due_at),
        zone: row.zone.clone(),
        result: row.result.clone().unwrap_or_default(),
        spend: if words.is_empty() {
            message!(messages, "goal-spend-nothing").english()
        } else {
            words.join(" · ")
        },
        spend_amounts,
        over_budget,
    })
}

fn burn_rate(
    clock: &StandingClock,
    spend: &GoalSpend,
    now: DateTime<Utc>,
    reports: &[space_goal_spend_report::Model],
) -> (Option<String>, Option<i64>) {
    let Some(budget) = spend.budget.as_ref().filter(|b| b.amount > 0.0) else {
        return (None, None);
    };
    let reported = spend.total.as_ref();
    if reported.is_none()
        && !period_reports(reports, clock.current.goal_id, clock.number(&clock.current))
            .iter()
            .any(|r| r.unsplit_amount.is_some())
    {
        return (None, None);
    }
    let elapsed = (now - clock.current.starts_at.to_utc()).num_milliseconds();
    if elapsed <= 0 {
        return (None, None);
    }
    if spend.coverage == Some(false) {
        return (
            Some(message!(messages, "goal-standing-partial").english()),
            None,
        );
    }
    let Some(reported) = reported else {
        return (None, None);
    };
    let span = (clock.current.due_at - clock.current.starts_at).num_milliseconds();
    if span <= 0 {
        return (None, None);
    }
    let pace = reported.amount / budget.amount / (elapsed as f64 / span as f64) * 100.0;
    let rounded = pace.round();
    if !rounded.is_finite() || rounded < i64::MIN as f64 || rounded >= -(i64::MIN as f64) {
        return (None, None);
    }
    let percent = rounded as i64;
    (
        Some(
            message!(
                messages,
                "goal-standing-burn",
                percent = MessageValue::Text(percent.to_string()),
                period = MessageValue::Text(clock.period.clone())
            )
            .english(),
        ),
        Some(percent),
    )
}

pub(super) async fn read(
    (tx, now): (&DatabaseTransaction, DateTime<Utc>),
    row: &space_goal::Model,
    spend: &GoalSpend,
) -> Result<Option<GoalStanding>, GoalError> {
    Ok(reads(
        tx,
        from_ref(row),
        &HashMap::from([(row.id, spend.clone())]),
        now,
    )
    .await?
    .remove(&row.id))
}
