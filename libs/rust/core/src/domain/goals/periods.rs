use std::collections::HashMap;
use std::slice::from_ref;

use chrono::{DateTime, FixedOffset, Utc};
use jiff::{Timestamp, ToSpan, civil::Date, tz::TimeZone};
use lorebay_messages::{Value as MessageValue, message};
use sea_orm::{DatabaseTransaction, DbErr, IntoActiveModel, Set};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::{GoalError, health};
use crate::domain::id::primary_key;
use crate::entity::{space_goal, space_goal_period, space_goal_pursuit, space_goal_terms};
use crate::operation::object_refs;
use crate::repository::{GoalPeriodRepository, GoalPursuitRepository, GoalTermsRepository};
use crate::{GOAL_UPDATE_MISSED, Write, messages};

pub(super) fn due_date(date: Date, cadence: &str, due_day: i32) -> anyhow::Result<Date> {
    Ok(match cadence {
        "daily" => date.checked_add(1.days())?,
        "weekly" => date.checked_add(7.days())?,
        "two_weeks" => date.checked_add(14.days())?,
        "monthly" => {
            let month = date.with().day(1).build()?.checked_add(1.months())?;
            month
                .with()
                .day(i8::try_from(due_day)?.min(month.days_in_month()))
                .build()?
        }
        _ => anyhow::bail!("Unknown stored goal cadence"),
    })
}

pub(super) fn next_due_at(
    last: &space_goal_period::Model,
    cadence: &str,
    owner_zone: TimeZone,
) -> Result<DateTime<chrono::FixedOffset>, GoalError> {
    let date = Timestamp::from_millisecond(last.due_at.timestamp_millis())
        .map_err(anyhow::Error::from)?
        .to_zoned_datetime(TimeZone::get(&last.zone).map_err(anyhow::Error::from)?)
        .date();
    let due = due_date(date, cadence, last.due_day)?;
    let at = due
        .to_zoned_datetime(owner_zone)
        .and_then(|d| d.end_of_day())
        .map_err(anyhow::Error::from)?;
    Ok(
        DateTime::from_timestamp_millis(at.timestamp().as_millisecond())
            .ok_or_else(|| anyhow::anyhow!("Goal due time outside stored range"))?
            .fixed_offset(),
    )
}

pub(super) async fn owner_zone(
    write: &Write<'_>,
    row: &space_goal::Model,
) -> Result<TimeZone, GoalError> {
    let name = write
        .state()
        .person_time_zone(write.transaction(), row.tenant_id, row.owner_person_id)
        .await?;
    Ok(name
        .as_deref()
        .map(TimeZone::get)
        .transpose()
        .map_err(anyhow::Error::from)?
        .unwrap_or(TimeZone::UTC))
}

pub(super) async fn open(
    write: &Write<'_>,
    row: &space_goal::Model,
    terms: &space_goal_terms::Model,
) -> Result<(), GoalError> {
    open_at(write, row, terms, row.active_since.with_timezone(&Utc)).await
}

pub(super) async fn open_at(
    write: &Write<'_>,
    row: &space_goal::Model,
    terms: &space_goal_terms::Model,
    starts: DateTime<Utc>,
) -> Result<(), GoalError> {
    let previous = GoalPeriodRepository::builder()
        .connection(write.transaction())
        .build()
        .for_goals(&[row.id])
        .await?;
    let zone = owner_zone(write, row).await?;
    let date = Timestamp::from_millisecond(starts.timestamp_millis())
        .map_err(anyhow::Error::from)?
        .to_zoned_datetime(zone.clone())
        .date();
    insert(
        write,
        row,
        terms,
        (previous.last().map_or(1, |p| p.number + 1), starts),
        (date, i32::from(date.day()), zone),
    )
    .await?;
    Ok(())
}

async fn insert(
    write: &Write<'_>,
    row: &space_goal::Model,
    terms: &space_goal_terms::Model,
    (number, starts): (i64, DateTime<Utc>),
    (date, due_day, zone): (Date, i32, TimeZone),
) -> Result<space_goal_period::Model, GoalError> {
    let due = due_date(date, &terms.cadence, due_day)?;
    let end = due
        .to_zoned_datetime(zone.clone())
        .and_then(|at| at.end_of_day())
        .map_err(anyhow::Error::from)?;
    let due_at = DateTime::from_timestamp_millis(end.timestamp().as_millisecond())
        .ok_or_else(|| anyhow::anyhow!("Goal due time outside stored range"))?;
    // Grace is part of the cadence contract, preserved with each due time.
    let days = match terms.cadence.as_str() {
        "daily" | "weekly" => 1,
        "two_weeks" => 2,
        "monthly" => i64::from(due.days_in_month()) / 7,
        _ => 1,
    };
    let missing = end.checked_add(days.days()).map_err(anyhow::Error::from)?;
    let missing_at = DateTime::from_timestamp_millis(missing.timestamp().as_millisecond())
        .ok_or_else(|| anyhow::anyhow!("Goal grace time outside stored range"))?;
    Ok(GoalPeriodRepository::builder()
        .connection(write.transaction())
        .build()
        .insert(space_goal_period::ActiveModel {
            id: Set(primary_key()),
            tenant_id: Set(row.tenant_id),
            goal_id: Set(row.id),
            number: Set(number),
            starts_at: Set(starts.fixed_offset()),
            due_at: Set(due_at.fixed_offset()),
            missing_at: Set(missing_at.fixed_offset()),
            zone: Set(zone.iana_name().unwrap_or("UTC").to_owned()),
            due_day: Set(due_day),
            outcome: Set(None),
            result: Set(None),
            ended_at: Set(None),
            finish_state: Set(None),
            finished_by_person_id: Set(None),
            finish_reason: Set(None),
            tasks_done: Set(None),
            tasks_failed: Set(None),
            tasks_open: Set(None),
            health: Set(None),
            health_reason: Set(None),
            created_at: Set(health::now(write)?.fixed_offset()),
        })
        .await?)
}

pub(super) fn pursued_at(pursuits: &[space_goal_pursuit::Model], at: DateTime<Utc>) -> bool {
    pursuits
        .iter()
        .any(|p| p.started_at <= at && p.ended_at.is_none_or(|end| end > at))
}

pub(super) fn run_active_since(
    periods: &[space_goal_period::Model],
    period: &space_goal_period::Model,
) -> Option<chrono::DateTime<chrono::FixedOffset>> {
    let upto = periods
        .partition_point(|p| p.number <= period.number)
        .min(periods.len());
    let start = periods[..upto]
        .iter()
        .rposition(|p| p.number < period.number && p.outcome.as_deref() == Some("ended"))
        .map_or(0, |index| index + 1);
    periods[start..upto].first().map(|p| p.starts_at)
}

pub(super) fn active_periods(
    periods: &[space_goal_period::Model],
    active_since: DateTime<Utc>,
) -> Vec<&space_goal_period::Model> {
    let start = periods
        .iter()
        .rposition(|p| p.outcome.as_deref() == Some("ended"))
        .map_or(0, |index| index + 1);
    periods[start..]
        .iter()
        .filter(|p| p.starts_at >= active_since)
        .collect()
}

/// Advances one elapsed boundary while the caller holds the goal lock.
pub(super) async fn advance(
    write: &mut Write<'_>,
    row: &space_goal::Model,
    now: DateTime<Utc>,
    rest_until: Option<DateTime<Utc>>,
) -> Result<bool, GoalError> {
    if row.state != "active" {
        return Ok(false);
    }
    let periods = health_rows(write.transaction(), &[row.id], now).await?;
    let active = active_periods(&periods, row.active_since.with_timezone(&Utc));
    let pursuits = GoalPursuitRepository::builder()
        .connection(write.transaction())
        .build()
        .for_goal(row.id)
        .await?;
    let Some(last) = active.last().copied() else {
        return Ok(false);
    };
    if row.kind == "standing"
        && let Some(period) = active.iter().find(|p| {
            p.outcome.as_deref() == Some("closed") && p.result.is_none() && p.due_at <= now
        })
    {
        finish_result(write, row, period).await?;
        return Ok(true);
    }
    let missing = active.iter().copied().find(|p| {
        p.outcome.is_none() && p.missing_at <= now && rest_until.is_none_or(|until| now >= until)
    });
    if let Some(period) = missing.filter(|p| last.due_at > p.missing_at || last.due_at > now) {
        return mark_missing(write, row, period, &pursuits, now).await;
    }
    if last.due_at <= now {
        if last.outcome.is_none() && !pursued_at(&pursuits, last.due_at.with_timezone(&Utc)) {
            settle(write, last, "skipped", last.due_at.with_timezone(&Utc)).await?;
            let mut settled = last.clone();
            settled.outcome = Some("skipped".into());
            finish_result(write, row, &settled).await?;
        }
        insert_next(write, row, last).await?;
        return Ok(true);
    }
    if let Some(period) = missing {
        return mark_missing(write, row, period, &pursuits, now).await;
    }
    Ok(false)
}

async fn mark_missing(
    write: &mut Write<'_>,
    row: &space_goal::Model,
    period: &space_goal_period::Model,
    pursuits: &[space_goal_pursuit::Model],
    _now: DateTime<Utc>,
) -> Result<bool, GoalError> {
    let missing = pursued_at(pursuits, period.missing_at.with_timezone(&Utc));
    settle(
        write,
        period,
        if missing { "missing" } else { "skipped" },
        period.missing_at.with_timezone(&Utc),
    )
    .await?;
    let mut settled = period.clone();
    settled.outcome = Some(if missing { "missing" } else { "skipped" }.into());
    finish_result(write, row, &settled).await?;
    if missing {
        let number =
            report_number(write.transaction(), row.id, period, health::now(write)?).await?;
        write.record_kind_metadata(
            write
                .current_operation()
                .ok_or_else(|| anyhow::anyhow!("Missing period operation"))?,
            GOAL_UPDATE_MISSED,
            &row.tenant_id.to_string(),
            (
                vec![object_refs("goal", row.id, Some(row.space_id))],
                [("period".into(), serde_json::json!(number))].into(),
            ),
        );
    }
    Ok(true)
}

pub(super) async fn settle(
    write: &Write<'_>,
    period: &space_goal_period::Model,
    outcome: &str,
    now: DateTime<Utc>,
) -> Result<(), GoalError> {
    let mut active = period.clone().into_active_model();
    active.outcome = Set(Some(outcome.to_owned()));
    active.ended_at = Set(Some(now.fixed_offset()));
    if outcome != "skipped" {
        let counts = super::outline::work_counts_at(
            write.transaction(),
            period.tenant_id,
            period.goal_id,
            now,
        )
        .await?;
        active.tasks_done = Set(Some(counts.done));
        active.tasks_failed = Set(Some(counts.failed));
        active.tasks_open = Set(Some(counts.open));
    }
    GoalPeriodRepository::builder()
        .connection(write.transaction())
        .build()
        .update(active)
        .await?;
    Ok(())
}

pub(super) fn next_boundary(
    periods: &[space_goal_period::Model],
    row: &space_goal::Model,
    rest_until: Option<DateTime<Utc>>,
) -> Option<DateTime<Utc>> {
    let active = active_periods(periods, row.active_since.with_timezone(&Utc));
    active
        .last()
        .map(|p| p.due_at.with_timezone(&Utc))
        .into_iter()
        .chain(active.iter().filter(|p| p.outcome.is_none()).map(|p| {
            p.missing_at
                .with_timezone(&Utc)
                .max(rest_until.unwrap_or(p.missing_at.with_timezone(&Utc)))
        }))
        .chain(
            active
                .iter()
                .filter(|p| {
                    row.kind == "standing"
                        && p.result.is_none()
                        && p.outcome.as_deref() == Some("closed")
                })
                .map(|p| p.due_at.with_timezone(&Utc)),
        )
        .min()
}

pub(super) async fn end(
    write: &Write<'_>,
    row: &space_goal::Model,
    (ending, person): (&super::finish::Ending, Uuid),
    now: DateTime<Utc>,
) -> Result<Option<DateTime<Utc>>, GoalError> {
    let periods = ending_periods(write, row).await?;
    let repo = GoalPeriodRepository::builder()
        .connection(write.transaction())
        .build();
    let returned_reason = matches!(ending, super::finish::Ending::ReturnedToProposed).then(|| {
        message!(
            messages,
            "goal-health-ended",
            state = MessageValue::Text("proposed".into())
        )
        .english()
    });
    // Several grace windows can still be open after an outage; the goal ends them together.
    let open_ids: Vec<_> = periods
        .iter()
        .filter(|p| p.outcome.is_none() && (returned_reason.is_none() || p.health_reason.is_none()))
        .map(|p| p.id)
        .collect();
    if !open_ids.is_empty() {
        let mut active = space_goal_period::ActiveModel {
            outcome: Set(Some("ended".to_owned())),
            ended_at: Set(Some(now.fixed_offset())),
            finish_state: Set(Some(ending.state().into())),
            finished_by_person_id: Set(Some(person)),
            finish_reason: Set(match ending {
                super::finish::Ending::Dropped(reason) => Some(reason.clone()),
                _ => None,
            }),
            ..Default::default()
        };
        if let Some(reason) = &returned_reason {
            active.health = Set(None);
            active.health_reason = Set(Some(reason.clone()));
        }
        repo.update_many(&open_ids, active).await?;
    }
    if let Some(reason) = returned_reason {
        let closed_uncaptured_ids: Vec<_> = periods
            .iter()
            .filter(|p| p.outcome.is_some() && p.health_reason.is_none())
            .map(|p| p.id)
            .collect();
        repo.update_many(
            &closed_uncaptured_ids,
            space_goal_period::ActiveModel {
                health: Set(None),
                health_reason: Set(Some(reason)),
                ..Default::default()
            },
        )
        .await?;
        return Ok(None);
    }
    Ok(periods
        .iter()
        .filter(|p| p.health_reason.is_none())
        .map(|p| p.due_at.with_timezone(&Utc).max(now))
        .min())
}

pub(super) async fn restore(write: &Write<'_>, row: &space_goal::Model) -> Result<(), GoalError> {
    let repo = GoalPeriodRepository::builder()
        .connection(write.transaction())
        .build();
    let ended = repo
        .for_goals(&[row.id])
        .await?
        .into_iter()
        .filter(|p| p.outcome.as_deref() == Some("ended") && p.ended_at == row.finished_at)
        .collect::<Vec<_>>();
    let synthetic: Vec<_> = ended
        .iter()
        .filter(|p| p.ended_at.is_some_and(|end| end < p.starts_at))
        .map(|p| p.id)
        .collect();
    repo.delete_ids(&synthetic).await?;
    let ids: Vec<_> = ended
        .into_iter()
        .filter(|p| !synthetic.contains(&p.id))
        .map(|p| p.id)
        .collect();
    repo.update_many(
        &ids,
        space_goal_period::ActiveModel {
            outcome: Set(None),
            ended_at: Set(None),
            finish_state: Set(None),
            finished_by_person_id: Set(None),
            finish_reason: Set(None),
            tasks_done: Set(None),
            tasks_failed: Set(None),
            tasks_open: Set(None),
            health: Set(None),
            health_reason: Set(None),
            ..Default::default()
        },
    )
    .await?;
    Ok(())
}

pub(super) async fn initialize(
    write: &Write<'_>,
    row: space_goal::Model,
) -> Result<space_goal::Model, GoalError> {
    let terms = GoalTermsRepository::builder()
        .connection(write.transaction())
        .build()
        .at_version(row.id, row.terms_version)
        .await?
        .ok_or(GoalError::NotFound)?;
    open(write, &row, &terms).await?;
    let loaded = health::load_facts(write, from_ref(&row)).await?;
    let derived = loaded.derive(
        &row,
        None,
        (health::now(write)?, write.task_settings().stalled_after),
    )?;
    let mut active = row.into_active_model();
    derived.set(&mut active);
    Ok(crate::repository::GoalRepository::builder()
        .connection(write.transaction())
        .build()
        .update(active)
        .await?)
}

pub(super) fn snapshot_boundary(periods: &[space_goal_period::Model]) -> Option<DateTime<Utc>> {
    periods
        .iter()
        .filter(|p| p.health_reason.is_none())
        .filter_map(|p| p.ended_at.map(|end| p.due_at.max(end).with_timezone(&Utc)))
        .min()
}

async fn insert_next(
    write: &Write<'_>,
    row: &space_goal::Model,
    last: &space_goal_period::Model,
) -> Result<space_goal_period::Model, GoalError> {
    let terms = GoalTermsRepository::builder()
        .connection(write.transaction())
        .build()
        .at_version(row.id, row.terms_version)
        .await?
        .ok_or(GoalError::NotFound)?;
    let date = Timestamp::from_millisecond(last.due_at.timestamp_millis())
        .map_err(anyhow::Error::from)?
        .to_zoned_datetime(TimeZone::get(&last.zone).map_err(anyhow::Error::from)?)
        .date();
    insert(
        write,
        row,
        &terms,
        (
            last.number + 1,
            last.due_at.with_timezone(&Utc) + chrono::Duration::milliseconds(1),
        ),
        (date, last.due_day, owner_zone(write, row).await?),
    )
    .await
}

pub(in crate::domain) async fn hold_after_close(
    write: &Write<'_>,
    goals: &[Uuid],
) -> Result<(), sea_orm::DbErr> {
    if let Some(end) = GoalPeriodRepository::builder()
        .connection(write.transaction())
        .build()
        .last_close(goals)
        .await?
    {
        write.hold_time_after(end.timestamp_millis());
    }
    Ok(())
}

pub(super) async fn close_time(
    write: &Write<'_>,
    row: &space_goal::Model,
    now: DateTime<Utc>,
) -> Result<DateTime<Utc>, GoalError> {
    Ok(GoalPeriodRepository::builder()
        .connection(write.transaction())
        .build()
        .latest_record_time(row.tenant_id, row.id)
        .await?
        .map_or(now, |at| now.max(at.with_timezone(&Utc))))
}

async fn ending_periods(
    write: &Write<'_>,
    row: &space_goal::Model,
) -> Result<Vec<space_goal_period::Model>, GoalError> {
    let mut periods = GoalPeriodRepository::builder()
        .connection(write.transaction())
        .build()
        .for_goals(&[row.id])
        .await?;
    if !periods.iter().any(|p| p.outcome.is_none())
        && let Some(last) = periods.last()
    {
        let next = insert_next(write, row, last).await?;
        periods.push(next);
    }
    Ok(periods)
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct StandingClock {
    pub period: String,
    pub first_number: i64,
    pub current: space_goal_period::Model,
    pub rows: Vec<space_goal_period::Model>,
    pub terms: Vec<space_goal_terms::Model>,
}

impl StandingClock {
    pub fn number(&self, period: &space_goal_period::Model) -> i64 {
        period.number - self.first_number + 1
    }

    pub fn terms_at(&self, at: DateTime<FixedOffset>) -> Option<&space_goal_terms::Model> {
        self.terms
            .iter()
            .filter(|t| t.made_at <= at)
            .max_by_key(|t| t.version)
    }
}

pub(super) async fn standing_clocks(
    tx: &DatabaseTransaction,
    goals: &[Uuid],
    now: DateTime<Utc>,
) -> Result<HashMap<Uuid, StandingClock>, DbErr> {
    let terms = GoalTermsRepository::builder()
        .connection(tx)
        .build()
        .standing_starts(goals)
        .await?;
    if terms.is_empty() {
        return Ok(HashMap::new());
    }
    let periods = GoalPeriodRepository::builder()
        .connection(tx)
        .build()
        .for_goals(goals)
        .await?;
    let mut clocks: HashMap<Uuid, StandingClock> = HashMap::new();
    for term in terms {
        if let Some(clock) = clocks.get_mut(&term.goal_id) {
            clock.terms.push(term);
            continue;
        }
        if let Some(mut clock) = standing_clock(&term, &periods, now)? {
            let goal_id = term.goal_id;
            clock.terms.push(term);
            clocks.insert(goal_id, clock);
        }
    }
    Ok(clocks)
}

pub(super) async fn finding_bounds(
    tx: &DatabaseTransaction,
    goals: &[Uuid],
    now: DateTime<Utc>,
) -> Result<HashMap<Uuid, (DateTime<chrono::FixedOffset>, DateTime<chrono::FixedOffset>)>, DbErr> {
    Ok(standing_clocks(tx, goals, now)
        .await?
        .into_iter()
        .map(|(id, c)| (id, (c.current.starts_at, c.current.due_at)))
        .collect())
}

pub(super) async fn finish_result(
    write: &mut Write<'_>,
    row: &space_goal::Model,
    period: &space_goal_period::Model,
) -> Result<(), GoalError> {
    let now = health::now(write)?;
    if row.kind != "standing" || period.result.is_some() || period.due_at > now {
        return Ok(());
    }
    let clocks = standing_clocks(write.transaction(), &[row.id], now).await?;
    let Some(clock) = clocks
        .get(&row.id)
        .filter(|c| period.number >= c.first_number)
    else {
        return Ok(());
    };
    let Some(result) = period_result(write, row, period).await? else {
        return Ok(());
    };
    let mut active = period.clone().into_active_model();
    active.result = Set(Some(result.into()));
    GoalPeriodRepository::builder()
        .connection(write.transaction())
        .build()
        .update(active)
        .await?;
    let number = clock.number(period);
    write.record_kind_metadata(
        crate::WriteOperation::AddGoalPeriods,
        crate::GOAL_PERIOD_ENDED,
        &row.tenant_id.to_string(),
        (
            vec![object_refs("goal", row.id, Some(row.space_id))],
            [
                ("period".into(), serde_json::json!(number)),
                ("result".into(), serde_json::json!(result)),
            ]
            .into(),
        ),
    );
    Ok(())
}

pub(super) fn standing_clock(
    terms: &space_goal_terms::Model,
    periods: &[space_goal_period::Model],
    now: DateTime<Utc>,
) -> Result<Option<StandingClock>, DbErr> {
    let rows: Vec<_> = periods
        .iter()
        .filter(|p| {
            p.goal_id == terms.goal_id
                && if terms.version == 1 {
                    p.starts_at >= terms.made_at
                } else {
                    p.starts_at > terms.made_at
                }
        })
        .cloned()
        .collect();
    let (Some(first), Some(last)) = (
        rows.first(),
        rows.iter()
            .rev()
            .find(|p| p.starts_at <= now)
            .or_else(|| rows.first()),
    ) else {
        return Ok(None);
    };
    let mut current = last.clone();
    while current.due_at < now && current.outcome.as_deref() != Some("ended") {
        current.starts_at = current.due_at + chrono::Duration::milliseconds(1);
        current.due_at = next_due_at(
            &current,
            &terms.cadence,
            TimeZone::get(&current.zone).map_err(|e| DbErr::Custom(e.to_string()))?,
        )
        .map_err(|e| DbErr::Custom(e.to_string()))?;
        current.number += 1;
        current.id = Uuid::nil();
        current.outcome = None;
        current.result = None;
    }
    Ok(Some(StandingClock {
        period: terms.period.clone().unwrap_or_default(),
        first_number: first.number,
        current,
        rows,
        terms: Vec::new(),
    }))
}

pub(super) async fn terms_version_at(
    tx: &DatabaseTransaction,
    row: &space_goal::Model,
    at: DateTime<chrono::FixedOffset>,
) -> Result<i64, DbErr> {
    let terms = GoalTermsRepository::builder()
        .connection(tx)
        .build()
        .history_through(row.tenant_id, row.id, Some(at))
        .await?;
    Ok(terms
        .iter()
        .max_by_key(|t| t.version)
        .map_or(row.terms_version, |t| t.version))
}

async fn period_result(
    write: &Write<'_>,
    row: &space_goal::Model,
    period: &space_goal_period::Model,
) -> Result<Option<&'static str>, GoalError> {
    Ok(match period.outcome.as_deref() {
        Some("closed") => {
            let version = terms_version_at(write.transaction(), row, period.due_at).await?;
            let checks = crate::repository::GoalTermCheckRepository::builder()
                .connection(write.transaction())
                .build()
                .at_version(row.id, version)
                .await?;
            let bounds = HashMap::from([(row.id, (period.starts_at, period.due_at))]);
            let states = crate::repository::GoalFindingRepository::builder()
                .connection(write.transaction())
                .build()
                .states_at(&[(row.id, version)], &bounds)
                .await?;
            if states.iter().filter(|s| s.state == "passed").count() == checks.len() {
                Some("held")
            } else {
                Some("failed")
            }
        }
        Some("missing" | "skipped") => Some("update_missing"),
        _ => None,
    })
}

pub(super) async fn health_rows(
    tx: &DatabaseTransaction,
    goals: &[Uuid],
    now: DateTime<Utc>,
) -> Result<Vec<space_goal_period::Model>, DbErr> {
    let mut rows = GoalPeriodRepository::builder()
        .connection(tx)
        .build()
        .for_goals(goals)
        .await?;
    let clocks = standing_clocks(tx, goals, now).await?;
    rows.retain(|p| {
        clocks
            .get(&p.goal_id)
            .is_none_or(|c| p.number >= c.first_number)
    });
    Ok(rows)
}

pub(super) async fn report_number(
    tx: &DatabaseTransaction,
    goal: Uuid,
    period: &space_goal_period::Model,
    now: DateTime<Utc>,
) -> Result<i64, DbErr> {
    Ok(standing_clocks(tx, &[goal], now)
        .await?
        .get(&goal)
        .map_or(period.number, |c| c.number(period)))
}
