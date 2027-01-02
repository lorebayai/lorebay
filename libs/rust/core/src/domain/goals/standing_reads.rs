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
use super::{GoalError, GoalSpend};
use crate::entity::{space_goal, space_goal_period, space_goal_spend_report};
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
    pub burn_rate: Option<String>,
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
            let held = settled
                .iter()
                .filter(|p| p.result.as_deref() == Some("held"))
                .count();
            let periods = settled
                .iter()
                .rev()
                .take(PERIODS_SHOWN)
                .map(|p| period(&clock, p, reports))
                .collect::<Result<_, _>>()?;
            let burn_rate = spends
                .get(&id)
                .and_then(|s| burn_rate(&clock, s, now, reports));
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
                        held = MessageValue::Count(held as i64),
                        total = MessageValue::Count(settled.len() as i64)
                    )
                    .english(),
                    burn_rate,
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

fn period(
    clock: &StandingClock,
    row: &space_goal_period::Model,
    reports: &[space_goal_spend_report::Model],
) -> Result<GoalStandingPeriod, GoalError> {
    let number = clock.number(row);
    let amounts = period_reports(reports, row.goal_id, number);
    let mut totals: BTreeMap<String, f64> = BTreeMap::new();
    for r in amounts.iter().filter(|r| r.period_amount.is_some()) {
        *totals.entry(r.unit.clone()).or_default() += r.amount;
    }
    let mut words: Vec<_> = totals
        .iter()
        .map(|(unit, total)| amount(total, unit))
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
    })
}

fn burn_rate(
    clock: &StandingClock,
    spend: &GoalSpend,
    now: DateTime<Utc>,
    reports: &[space_goal_spend_report::Model],
) -> Option<String> {
    let budget = spend.budget.as_ref().filter(|b| b.amount > 0.0)?;
    let reported = spend.total.as_ref();
    if reported.is_none()
        && !period_reports(reports, clock.current.goal_id, clock.number(&clock.current))
            .iter()
            .any(|r| r.unsplit_amount.is_some())
    {
        return None;
    }
    let elapsed = (now - clock.current.starts_at.to_utc()).num_milliseconds();
    if elapsed <= 0 {
        return None;
    }
    if spend.coverage == Some(false) {
        return Some(message!(messages, "goal-standing-partial").english());
    }
    let reported = reported?;
    let span = (clock.current.due_at - clock.current.starts_at).num_milliseconds();
    let pace = reported.amount / budget.amount / (elapsed as f64 / span as f64) * 100.0;
    Some(
        message!(
            messages,
            "goal-standing-burn",
            percent = MessageValue::Text(pace.round().to_string()),
            period = MessageValue::Text(clock.period.clone())
        )
        .english(),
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
