use std::collections::HashMap;
use std::slice::from_ref;

use chrono::{DateTime, FixedOffset, NaiveDate, Utc};
use jiff::{Timestamp, tz::TimeZone};
use lorebay_http::ApiTime;
use lorebay_messages::{Value as MessageValue, message};
use sea_orm::{DatabaseTransaction, IntoActiveModel, Set};
use uuid::Uuid;

use super::read::doing_now_age;
use super::words::api_time;
use super::words::enum_value;
use super::words::person;
use super::{GoalError, GoalHealth, GoalHealthPeriod, GoalUpdate, NewRoundUsed, health, periods};
use crate::domain::comments::PersonRef;
use crate::domain::notification_reads::format_month_day;
use crate::domain::people::people_with_former;
use crate::entity::{space_goal, space_goal_period, space_goal_terms, space_goal_update};
use crate::messages;
use crate::repository::{
    GoalPeriodRepository, GoalTermsRepository, GoalUpdateRepository, GoalUpdateResultRepository,
    TaskRepository,
};
use crate::{Caller, LibraryState, Write};

#[derive(Clone, Debug, typed_builder::TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(in crate::domain) struct UpdateReads {
    pub periods: HashMap<Uuid, Vec<space_goal_period::Model>>,
    pub updates: HashMap<Uuid, space_goal_update::Model>,
    terms: HashMap<Uuid, space_goal_terms::Model>,
    reset_times: HashMap<Uuid, DateTime<FixedOffset>>,
    zones: HashMap<Uuid, String>,
}

pub(in crate::domain) async fn load(
    tx: &DatabaseTransaction,
    state: &LibraryState,
    rows: &[space_goal::Model],
) -> Result<UpdateReads, GoalError> {
    let ids: Vec<_> = rows.iter().map(|r| r.id).collect();
    let mut periods = HashMap::<_, Vec<_>>::new();
    for period in GoalPeriodRepository::builder()
        .connection(tx)
        .build()
        .for_goals(&ids)
        .await?
    {
        periods.entry(period.goal_id).or_default().push(period);
    }
    let updates = GoalUpdateRepository::builder()
        .connection(tx)
        .build()
        .latest_for(&ids)
        .await?
        .into_iter()
        .map(|u| (u.goal_id, u))
        .collect();
    let pairs: Vec<_> = rows.iter().map(|r| (r.id, r.terms_version)).collect();
    let terms = GoalTermsRepository::builder()
        .connection(tx)
        .build()
        .current_for(&pairs)
        .await?
        .into_iter()
        .map(|t| (t.goal_id, t))
        .collect();
    let reset_times = health::check_reset_times(tx, &pairs).await?;
    let zones = if let Some(row) = rows.first() {
        state
            .person_time_zones(
                tx,
                row.tenant_id,
                &rows.iter().map(|r| r.owner_person_id).collect::<Vec<_>>(),
            )
            .await?
    } else {
        HashMap::new()
    };
    Ok(UpdateReads {
        zones,
        periods,
        updates,
        terms,
        reset_times,
    })
}

impl UpdateReads {
    pub(super) fn age(&self, goal: Uuid, now: DateTime<Utc>) -> Option<String> {
        self.updates
            .get(&goal)
            .map(|update| doing_now_age(now, update.created_at))
    }

    pub(super) fn missing(&self, row: &space_goal::Model) -> bool {
        let periods = self.periods.get(&row.id).map_or(&[][..], Vec::as_slice);
        let period = periods::active_periods(periods, row.active_since.with_timezone(&Utc))
            .into_iter()
            .rev()
            .find(|p| p.outcome.is_some());
        period.is_some_and(|p| {
            p.outcome.as_deref() == Some("missing")
                && self
                    .updates
                    .get(&row.id)
                    .is_none_or(|u| Some(u.created_at) < p.ended_at)
        })
    }

    pub(super) fn next_due(
        &self,
        row: &space_goal::Model,
        _now: DateTime<Utc>,
        pursued: bool,
    ) -> Result<Option<DateTime<chrono::FixedOffset>>, GoalError> {
        if !pursued || row.state != "active" {
            return Ok(None);
        }
        let periods = self.periods.get(&row.id).map_or(&[][..], Vec::as_slice);
        let active = periods::active_periods(periods, row.active_since.with_timezone(&Utc));
        if let Some(period) = active.iter().copied().find(|p| p.outcome.is_none()) {
            return Ok(Some(period.due_at));
        }
        let Some(last) = active.last().copied() else {
            return Ok(None);
        };
        let terms = self.terms.get(&row.id).ok_or(GoalError::NotFound)?;
        let zone = TimeZone::get(&last.zone).map_err(anyhow::Error::from)?;
        let date = Timestamp::from_millisecond(last.due_at.timestamp_millis())
            .map_err(anyhow::Error::from)?
            .to_zoned_datetime(zone.clone())
            .date();
        let due = periods::due_date(date, &terms.cadence, last.due_day)?;
        let next_zone = self
            .zones
            .get(&row.owner_person_id)
            .map(|name| TimeZone::get(name))
            .transpose()
            .map_err(anyhow::Error::from)?
            .unwrap_or(TimeZone::UTC);
        let at = due
            .to_zoned_datetime(next_zone)
            .and_then(|d| d.end_of_day())
            .map_err(anyhow::Error::from)?;
        Ok(
            DateTime::from_timestamp_millis(at.timestamp().as_millisecond())
                .map(|at| at.fixed_offset()),
        )
    }

    pub(super) fn health(
        &self,
        row: &space_goal::Model,
        pursuer: Option<&super::GoalPursuer>,
        (mut health, preserved): (GoalHealth, Option<String>),
        now: DateTime<Utc>,
    ) -> Result<GoalHealth, GoalError> {
        let periods = self.periods.get(&row.id).map_or(&[][..], Vec::as_slice);
        let active = periods::active_periods(periods, row.active_since.with_timezone(&Utc));
        let first = active.first().map(|p| p.due_at);
        let ready = first.is_some_and(|due| due <= now);
        let reset_at = self.reset_times.get(&row.id).copied();
        let stated = self.updates.get(&row.id).filter(|u| {
            pursuer.is_some_and(|p| p.agent.id == u.agent_id && p.since <= api_time(u.created_at))
                && u.stopped_reason.is_none()
                && health::update_is_current(u, reset_at)
        });
        health.stated = stated.map(|u| {
            message!(
                messages,
                "goal-health-stated",
                agent = MessageValue::Text(pursuer.map_or(String::new(), |p| p.agent.name.clone())),
                health = MessageValue::Text(u.health.clone()),
                headline = MessageValue::Text(u.headline.clone())
            )
            .english()
        });
        if !has_reason_rule(row) {
            health.reason = match stated {
                Some(update) if row.health.as_deref() == Some(update.health.as_str()) => {
                    health.stated.clone().unwrap_or_default()
                }
                _ if row.state != "active" => health.reason,
                _ if pursuer.is_none() => {
                    if ready {
                        message!(messages, "goal-health-no-agent").english()
                    } else {
                        message!(messages, "goal-health-new-no-agent").english()
                    }
                }
                _ => self.next_due(row, now, true)?.map_or_else(
                    || health.reason.clone(),
                    |due| {
                        let date = MessageValue::Text(
                            self.due_day(row, due)
                                .unwrap_or_else(|_| format_month_day(due)),
                        );
                        if ready {
                            message!(messages, "goal-health-update-due", date = date).english()
                        } else {
                            message!(messages, "goal-health-first-due", date = date).english()
                        }
                    },
                ),
            };
        }
        health.history = history(periods);
        if let Some(reason) = preserved {
            health.reason = reason;
        }
        Ok(health)
    }
}

fn history(periods: &[space_goal_period::Model]) -> Vec<GoalHealthPeriod> {
    periods
        .iter()
        .filter_map(|period| {
            Some(GoalHealthPeriod {
                period: period_words(period),
                health: period.health.as_deref().map(enum_value).transpose().ok()?,
                reason: period.health_reason.clone()?,
            })
        })
        .collect()
}

fn has_reason_rule(row: &space_goal::Model) -> bool {
    row.health_rules
        .as_ref()
        .and_then(|v| serde_json::from_value::<Vec<health::HealthRule>>(v.clone()).ok())
        .is_some_and(|rules| {
            rules
                .iter()
                .any(|r| Some(r.health().as_str()) == row.health.as_deref())
        })
}

fn period_words(period: &space_goal_period::Model) -> String {
    let start = date_in_zone(period.starts_at, &period.zone)
        .unwrap_or_else(|_| format_month_day(period.starts_at));
    let end = date_in_zone(period.due_at, &period.zone)
        .unwrap_or_else(|_| format_month_day(period.due_at));
    if start.split_once(' ').map(|p| p.0) == end.split_once(' ').map(|p| p.0) {
        format!(
            "{start}–{}",
            end.split_once(' ').map_or(end.as_str(), |p| p.1)
        )
    } else {
        format!("{start} – {end}")
    }
}

pub(super) async fn latest(
    (tx, state, caller): (&DatabaseTransaction, &LibraryState, &Caller),
    row: &space_goal::Model,
    goal: &super::Goal,
) -> Result<Option<GoalUpdate>, GoalError> {
    let reads = load(tx, state, from_ref(row)).await?;
    let Some(update) = reads.updates.get(&row.id) else {
        return Ok(None);
    };
    let (agent, sponsor) = update_author((tx, state, caller), row, update).await?;
    let results = linked_results(tx, update.id).await?;
    let words = if update.done {
        message!(
            messages,
            "goal-update-done",
            agent = MessageValue::Text(agent.name.clone()),
            passed = MessageValue::Count(
                i64::try_from(
                    goal.terms
                        .checks
                        .iter()
                        .filter(|check| check.state == super::check_state::PASSED)
                        .count()
                )
                .unwrap_or(i64::MAX)
            ),
            total = MessageValue::Count(i64::try_from(goal.terms.checks.len()).unwrap_or(i64::MAX))
        )
        .english()
    } else {
        message!(
            messages,
            "goal-health-stated",
            agent = MessageValue::Text(agent.name.clone()),
            health = MessageValue::Text(update.health.clone()),
            headline = MessageValue::Text(update.headline.clone())
        )
        .english()
    };
    Ok(Some(GoalUpdate {
        id: update.id,
        headline: update.headline.clone(),
        health: enum_value(&update.health)?,
        agent,
        sponsor,
        plan: update.plan.clone(),
        verified: serde_json::from_value(update.verified.clone()).map_err(anyhow::Error::from)?,
        remaining: update.remaining.clone(),
        next: update.next.clone(),
        results,
        done: update.done,
        stopped: update.stopped_reason.clone(),
        spend_report_id: update.spend_report_id,
        at: api_time(update.created_at),
        age: doing_now_age(state.read_time(), update.created_at),
        next_update_due: goal.next_update_due,
        missing: reads.missing(row),
        words,
    }))
}

pub(super) async fn capture(
    write: &Write<'_>,
    row: &space_goal::Model,
    now: DateTime<Utc>,
) -> Result<(), GoalError> {
    let reads = load(write.transaction(), write.state(), from_ref(row)).await?;
    let Some(periods) = reads.periods.get(&row.id) else {
        return Ok(());
    };
    // Health is captured only when both the period's close and its due time have passed.
    if let Some(period) = periods.iter().find(|p| {
        p.health_reason.is_none() && p.ended_at.is_some_and(|end| end <= now) && p.due_at <= now
    }) {
        let mut active = period.clone().into_active_model();
        active.health = Set(row.health.clone());
        active.health_reason = Set(Some(capture_reason(write, row, &reads).await?));
        GoalPeriodRepository::builder()
            .connection(write.transaction())
            .build()
            .update(active)
            .await?;
    }
    Ok(())
}

pub(in crate::domain) async fn missed_update_notes(
    tx: &DatabaseTransaction,
    reads: &UpdateReads,
    rows: &[space_goal::Model],
) -> Result<HashMap<Uuid, String>, GoalError> {
    let missed = rows
        .iter()
        .filter(|row| reads.missing(row))
        .map(|row| {
            (
                row.id,
                reads
                    .updates
                    .get(&row.id)
                    .map_or(row.active_since, |u| u.created_at.max(row.active_since)),
            )
        })
        .collect::<Vec<_>>();
    let Some(first) = rows.first() else {
        return Ok(HashMap::new());
    };
    let counts = crate::repository::TaskResultRepository::builder()
        .connection(tx)
        .build()
        .counts_since_goals(first.tenant_id, &missed)
        .await?;
    Ok(missed
        .into_iter()
        .map(|(id, since)| {
            (
                id,
                lorebay_messages::message!(
                    messages,
                    "core-feed-goal-update-missing",
                    date = lorebay_messages::Value::Text(format_month_day(since)),
                    results = lorebay_messages::Value::Count(
                        i64::try_from(counts.get(&id).copied().unwrap_or(0)).unwrap_or(i64::MAX)
                    )
                )
                .english(),
            )
        })
        .collect())
}

async fn linked_results(
    tx: &DatabaseTransaction,
    id: Uuid,
) -> Result<Vec<NewRoundUsed>, GoalError> {
    let links = GoalUpdateResultRepository::builder()
        .connection(tx)
        .build()
        .for_update(id)
        .await?;
    let tasks: HashMap<_, _> = TaskRepository::builder()
        .connection(tx)
        .build()
        .by_ids(&links.iter().map(|r| r.task_id).collect::<Vec<_>>())
        .await?
        .into_iter()
        .map(|t| (t.id, t))
        .collect();
    let results = links
        .into_iter()
        .filter_map(|r| {
            tasks.get(&r.task_id).map(|t| NewRoundUsed {
                task: crate::encode_task_id(t.random_id),
                version: r.version,
            })
        })
        .collect();
    Ok(results)
}

async fn capture_reason(
    write: &Write<'_>,
    row: &space_goal::Model,
    reads: &UpdateReads,
) -> Result<String, GoalError> {
    if row.state != "active" {
        return Ok(message!(
            messages,
            "goal-health-ended",
            state = MessageValue::Text(row.state.clone())
        )
        .english());
    }
    let terms = reads.terms.get(&row.id).ok_or(GoalError::NotFound)?;
    let rules: Vec<health::HealthRule> = row
        .health_rules
        .clone()
        .map(serde_json::from_value)
        .transpose()
        .map_err(anyhow::Error::from)?
        .unwrap_or_default();
    if let Some(rule) = rules
        .iter()
        .find(|r| Some(r.health().as_str()) == row.health.as_deref())
    {
        if matches!(rule, health::HealthRule::Blocked) {
            return capture_block_reason(write, row).await;
        }
        if matches!(rule, health::HealthRule::OverBudget) {
            return budget_reason(write, row, terms).await;
        }
        let deadline = terms
            .deadline
            .as_deref()
            .and_then(|date| NaiveDate::parse_from_str(date, "%Y-%m-%d").ok());
        return Ok(rule.reason(
            deadline,
            write.state().read_time().date_naive(),
            &super::change::goal_key(row),
        ));
    }
    let pursuit = super::pursuit::latest_row(write, row.id)
        .await?
        .filter(|p| p.ended_at.is_none());
    if let Some(update) = reads.updates.get(&row.id).filter(|u| {
        pursuit.as_ref().is_some_and(|p| p.id == u.pursuit_id)
            && u.stopped_reason.is_none()
            && health::update_is_current(u, reads.reset_times.get(&row.id).copied())
    }) {
        return snapshot_statement(write, row, update).await;
    }
    if let Some(due) = reads.next_due(row, write.state().read_time(), pursuit.is_some())? {
        return Ok(message!(
            messages,
            "goal-health-update-due",
            date = MessageValue::Text(reads.due_day(row, due)?)
        )
        .english());
    }
    Ok(message!(messages, "goal-health-no-agent").english())
}

async fn capture_block_reason(
    write: &Write<'_>,
    row: &space_goal::Model,
) -> Result<String, GoalError> {
    let now = write.state().read_time();
    let waits = super::requests::waiting(
        write.transaction(),
        &row.tenant_id.to_string(),
        from_ref(row),
        now,
    )
    .await?;
    let block = waits
        .get(&row.id)
        .and_then(|waits| waits.iter().find(|wait| wait.kind == "blocked_goal"))
        .ok_or(GoalError::NotFound)?;
    Ok(message!(
        messages,
        "goal-block-waiting",
        person = MessageValue::Text(block.waits_on.name.clone()),
        needs = MessageValue::Text(block.needs.clone().unwrap_or_default()),
        days = MessageValue::Count((now - block.since.0).num_days().max(0))
    )
    .english())
}

async fn budget_reason(
    write: &Write<'_>,
    row: &space_goal::Model,
    terms: &space_goal_terms::Model,
) -> Result<String, GoalError> {
    let (Some(budget), Some(unit)) = (terms.budget_amount, terms.budget_unit.as_ref()) else {
        return Ok(String::new());
    };
    let totals = crate::repository::GoalSpendReportRepository::builder()
        .connection(write.transaction())
        .build()
        .totals(row.tenant_id, &[row.id])
        .await?;
    let total = totals
        .into_iter()
        .find(|(_, key, _)| key == &unit.to_lowercase())
        .map_or(0.0, |(_, _, total)| total);
    Ok(super::spend_words::over_budget_words(total, budget, unit))
}

pub(super) fn date_in_zone(at: DateTime<FixedOffset>, zone: &str) -> Result<String, GoalError> {
    let zoned = Timestamp::from_millisecond(at.timestamp_millis())
        .map_err(anyhow::Error::from)?
        .to_zoned_datetime(TimeZone::get(zone).map_err(anyhow::Error::from)?);
    let offset = FixedOffset::east_opt(zoned.offset().seconds())
        .ok_or_else(|| anyhow::anyhow!("Invalid stored goal zone offset"))?;
    Ok(format_month_day(at.with_timezone(&offset)))
}

impl UpdateReads {
    fn due_day(
        &self,
        row: &space_goal::Model,
        due: DateTime<FixedOffset>,
    ) -> Result<String, GoalError> {
        let periods = self.periods.get(&row.id).map_or(&[][..], Vec::as_slice);
        let period = periods::active_periods(periods, row.active_since.with_timezone(&Utc))
            .into_iter()
            .find(|p| p.outcome.is_none());
        let zone = period
            .map(|p| p.zone.as_str())
            .or_else(|| self.zones.get(&row.owner_person_id).map(String::as_str))
            .unwrap_or("UTC");
        date_in_zone(due, zone)
    }
}

pub(super) async fn read_health(
    (tx, state): (&DatabaseTransaction, &LibraryState),
    row: &space_goal::Model,
    pursuer: Option<&super::GoalPursuer>,
    health: (GoalHealth, Option<String>),
) -> Result<(GoalHealth, Option<ApiTime>), GoalError> {
    let updates = load(tx, state, from_ref(row)).await?;
    let due = updates
        .next_due(row, state.read_time(), pursuer.is_some())?
        .map(api_time);
    Ok((
        updates.health(row, pursuer, health, state.read_time())?,
        due,
    ))
}

async fn update_author(
    (tx, state, caller): (&DatabaseTransaction, &LibraryState, &Caller),
    row: &space_goal::Model,
    update: &space_goal_update::Model,
) -> Result<(super::GoalAgent, PersonRef), GoalError> {
    let agents = super::pursuit::named_agents(
        (tx, state),
        &caller.tenant_id,
        &[row.space_id],
        &[update.agent_id],
        Some(caller),
    )
    .await?;
    let people = people_with_former(
        tx,
        &caller.tenant_id,
        &[update.sponsor_person_id.to_string()],
    )
    .await?;
    let agent = agents
        .get(&update.agent_id)
        .cloned()
        .ok_or_else(|| anyhow::anyhow!("Missing goal update author"))?;
    Ok((agent, person(&people, update.sponsor_person_id)?))
}

async fn snapshot_statement(
    write: &Write<'_>,
    row: &space_goal::Model,
    update: &space_goal_update::Model,
) -> Result<String, GoalError> {
    let agents = super::pursuit::named_agents(
        (write.transaction(), write.state()),
        &row.tenant_id.to_string(),
        &[row.space_id],
        &[update.agent_id],
        None,
    )
    .await?;
    let agent = agents
        .get(&update.agent_id)
        .ok_or_else(|| anyhow::anyhow!("Missing goal update author"))?;
    Ok(message!(
        messages,
        "goal-health-stated",
        agent = MessageValue::Text(agent.name.clone()),
        health = MessageValue::Text(update.health.clone()),
        headline = MessageValue::Text(update.headline.clone())
    )
    .english())
}
