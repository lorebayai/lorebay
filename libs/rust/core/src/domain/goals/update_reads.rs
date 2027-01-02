use std::collections::{BTreeSet, HashMap};
use std::slice::from_ref;

use chrono::{DateTime, FixedOffset, Utc};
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
    GoalFindingRepository, GoalPeriodRepository, GoalTermCheckRepository, GoalTermsRepository,
    GoalUpdateRepository, GoalUpdateResultRepository, TaskRepository,
};
use crate::{Caller, LibraryState, Write};

#[derive(Clone, Debug, typed_builder::TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(in crate::domain) struct UpdateReads {
    pub periods: HashMap<Uuid, Vec<space_goal_period::Model>>,
    pub updates: HashMap<Uuid, space_goal_update::Model>,
    terms: HashMap<Uuid, space_goal_terms::Model>,
    reset_times: HashMap<Uuid, DateTime<FixedOffset>>,
    standing_first: HashMap<Uuid, i64>,
    zones: HashMap<Uuid, String>,
    #[builder(default = BTreeSet::new())]
    excluded_agents: BTreeSet<Uuid>,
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
    let standing_first = periods::standing_clocks(tx, &ids, state.read_time())
        .await?
        .into_iter()
        .map(|(id, c)| (id, c.first_number))
        .collect();
    Ok(UpdateReads {
        standing_first,
        zones,
        periods,
        updates,
        terms,
        reset_times,
        excluded_agents: BTreeSet::new(),
    })
}

pub(super) fn from_cache(row: &space_goal::Model, cache: &super::cache::GoalCache) -> UpdateReads {
    let periods = [(row.id, cache.periods.clone())].into();
    let updates = cache
        .updates
        .iter()
        .max_by_key(|u| (u.created_at, u.id))
        .map(|u| (row.id, u.clone()))
        .into_iter()
        .collect();
    let terms = cache
        .terms_at(row.terms_version)
        .map(|t| (row.id, t.clone()))
        .into_iter()
        .collect();
    let reset_times = cache
        .check_reset_at(row.terms_version)
        .map(|at| (row.id, at))
        .into_iter()
        .collect();
    let standing_first = cache
        .standing_clock_at(cache.read_time)
        .map(|c| (row.id, c.first_number))
        .into_iter()
        .collect();
    let zones = cache
        .owner_time_zone
        .clone()
        .map(|z| (row.owner_person_id, z))
        .into_iter()
        .collect();
    UpdateReads {
        standing_first,
        zones,
        periods,
        updates,
        terms,
        reset_times,
        excluded_agents: BTreeSet::new(),
    }
}

impl UpdateReads {
    /// Suppresses goal-update quotations authored by `agents` while keeping derived health.
    pub(in crate::domain) fn exclude_agents(&mut self, agents: BTreeSet<Uuid>) {
        self.excluded_agents = agents;
    }
    pub(super) fn active_rows(&self, row: &space_goal::Model) -> &[space_goal_period::Model] {
        let rows = self.periods.get(&row.id).map_or(&[][..], Vec::as_slice);
        let start = self
            .standing_first
            .get(&row.id)
            .map_or(0, |first| rows.partition_point(|p| p.number < *first));
        &rows[start..]
    }

    pub(super) fn age(&self, goal: Uuid, now: DateTime<Utc>) -> Option<String> {
        self.updates
            .get(&goal)
            .map(|update| doing_now_age(now, update.created_at))
    }

    pub(super) fn missing(&self, row: &space_goal::Model) -> bool {
        let periods = self.active_rows(row);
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
        let periods = self.active_rows(row);
        let active = periods::active_periods(periods, row.active_since.with_timezone(&Utc));
        if let Some(period) = active.iter().copied().find(|p| p.outcome.is_none()) {
            return Ok(Some(period.due_at));
        }
        let Some(last) = active.last().copied() else {
            return Ok(None);
        };
        let terms = self.terms.get(&row.id).ok_or(GoalError::NotFound)?;
        let next_zone = self
            .zones
            .get(&row.owner_person_id)
            .map(|name| TimeZone::get(name))
            .transpose()
            .map_err(anyhow::Error::from)?
            .unwrap_or(TimeZone::UTC);
        Ok(Some(periods::next_due_at(last, &terms.cadence, next_zone)?))
    }

    pub(super) fn health(
        &self,
        row: &space_goal::Model,
        pursuer: Option<&super::GoalPursuer>,
        (mut health, preserved): (GoalHealth, Option<String>),
        now: DateTime<Utc>,
    ) -> Result<GoalHealth, GoalError> {
        let periods = self.active_rows(row);
        let active = periods::active_periods(periods, row.active_since.with_timezone(&Utc));
        let first = active.first().map(|p| p.due_at);
        let ready = first.is_some_and(|due| due <= now);
        let reset_at = self.reset_times.get(&row.id).copied();
        let stated = self.updates.get(&row.id).filter(|u| {
            !self.excluded_agents.contains(&u.agent_id)
                && pursuer
                    .is_some_and(|p| p.agent.id == u.agent_id && p.since <= api_time(u.created_at))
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
        if !has_reason_rule(row, ready) {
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
        health.history = history(
            self.periods.get(&row.id).map_or(&[][..], Vec::as_slice),
            now,
            self.standing_first.get(&row.id).copied(),
        );
        if let Some(reason) = preserved {
            health.reason = reason;
        }
        Ok(health)
    }
}

fn history(
    periods: &[space_goal_period::Model],
    now: DateTime<Utc>,
    standing_first: Option<i64>,
) -> Vec<GoalHealthPeriod> {
    periods
        .iter()
        .filter(|p| standing_first.is_none() || p.due_at <= now)
        .filter(|p| p.ended_at.is_none_or(|end| end >= p.starts_at))
        .filter_map(|period| {
            Some(GoalHealthPeriod {
                period: period_words(period),
                health: period.health.as_deref().map(enum_value).transpose().ok()?,
                reason: period.health_reason.clone()?,
            })
        })
        .collect()
}

fn has_reason_rule(row: &space_goal::Model, ready: bool) -> bool {
    row.health_rules
        .as_ref()
        .and_then(|v| serde_json::from_value::<Vec<health::HealthRule>>(v.clone()).ok())
        .is_some_and(|rules| health::reason_rule(&rules, row.health.as_deref(), ready).is_some())
}

fn period_words(period: &space_goal_period::Model) -> String {
    period_dates(period, period)
}

pub(super) fn period_dates(
    first: &space_goal_period::Model,
    last: &space_goal_period::Model,
) -> String {
    let start = date_in_zone(first.starts_at, &first.zone)
        .unwrap_or_else(|_| format_month_day(first.starts_at));
    let end =
        date_in_zone(last.due_at, &last.zone).unwrap_or_else(|_| format_month_day(last.due_at));
    if start.split_once(' ').map(|p| p.0) == end.split_once(' ').map(|p| p.0) {
        format!(
            "{start}–{}",
            end.split_once(' ').map_or(end.as_str(), |p| p.1)
        )
    } else {
        format!("{start} – {end}")
    }
}

fn update_words(
    (checks_passed, checks_total): (usize, usize),
    agent: &super::GoalAgent,
    update: &space_goal_update::Model,
) -> String {
    if update.done {
        message!(
            messages,
            "goal-update-done",
            agent = MessageValue::Text(agent.name.clone()),
            passed = MessageValue::Count(i64::try_from(checks_passed).unwrap_or(i64::MAX)),
            total = MessageValue::Count(i64::try_from(checks_total).unwrap_or(i64::MAX))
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
    }
}

async fn report_time_counts(
    tx: &DatabaseTransaction,
    row: &space_goal::Model,
    update: &space_goal_update::Model,
    (periods, standing_first): (&[space_goal_period::Model], Option<i64>),
    cache: Option<&super::cache::GoalCache>,
) -> Result<(usize, usize), GoalError> {
    let from = standing_first.and_then(|first| {
        periods
            .iter()
            .find(|p| p.id == update.period_id)
            .or_else(|| {
                periods
                    .iter()
                    .filter(|p| p.goal_id == row.id && p.starts_at <= update.created_at)
                    .max_by_key(|p| p.starts_at)
            })
            .filter(|p| p.number >= first)
            .map(|p| p.starts_at)
    });
    Ok(match cache {
        Some(cache) => super::check_state::counts_at(
            (row, update.created_at, from),
            &cache.terms,
            &cache.term_checks,
            &cache.findings,
        ),
        None => {
            let terms = GoalTermsRepository::builder()
                .connection(tx)
                .build()
                .history_through(row.tenant_id, row.id, Some(update.created_at))
                .await?;
            let term_checks = GoalTermCheckRepository::builder()
                .connection(tx)
                .build()
                .for_goals(row.tenant_id, &[row.id])
                .await?;
            let findings = GoalFindingRepository::builder()
                .connection(tx)
                .build()
                .history_through(row.tenant_id, row.id, Some(update.created_at))
                .await?;
            super::check_state::counts_at(
                (row, update.created_at, from),
                &terms,
                &term_checks,
                &findings,
            )
        }
    })
}

pub(super) async fn latest(
    (tx, state, caller): (&DatabaseTransaction, &LibraryState, &Caller),
    row: &space_goal::Model,
    goal: &super::Goal,
    cache: Option<&super::cache::GoalCache>,
) -> Result<Option<GoalUpdate>, GoalError> {
    let reads = match cache {
        Some(cache) => from_cache(row, cache),
        None => load(tx, state, from_ref(row)).await?,
    };
    let Some(update) = reads.updates.get(&row.id) else {
        return Ok(None);
    };
    let (agent, sponsor) = match cache {
        Some(cache) => {
            let agents = cache.named_agents_in_memory(Some(caller), &[update.agent_id])?;
            let people = cache
                .people_with_former(
                    tx,
                    &caller.tenant_id,
                    &[update.sponsor_person_id.to_string()],
                )
                .await?;
            let agent = agents
                .get(&update.agent_id)
                .cloned()
                .ok_or_else(|| anyhow::anyhow!("Missing goal update author"))?;
            (agent, person(&people, update.sponsor_person_id)?)
        }
        None => update_author((tx, state, caller), row, update).await?,
    };
    let empty_periods = Vec::new();
    let periods = reads.periods.get(&row.id).unwrap_or(&empty_periods);
    let standing_first = reads.standing_first.get(&row.id).copied();
    let (checks_passed, checks_total) =
        report_time_counts(tx, row, update, (periods, standing_first), cache).await?;
    let results = linked_results(tx, update.id).await?;
    let words = update_words((checks_passed, checks_total), &agent, update);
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
        checks_passed,
        checks_total,
        words,
    }))
}

/// Retains the finite health before conversion resets findings and spending to a standing period.
pub(super) async fn capture_conversion(
    write: &Write<'_>,
    row: &space_goal::Model,
    now: DateTime<Utc>,
) -> Result<(), GoalError> {
    let reads = load(write.transaction(), write.state(), from_ref(row)).await?;
    let ids = reads
        .periods
        .get(&row.id)
        .into_iter()
        .flatten()
        .filter(|p| {
            p.starts_at <= now
                && p.ended_at.is_some_and(|end| end <= now)
                && p.health_reason.is_none()
        })
        .map(|p| p.id)
        .collect::<Vec<_>>();
    if ids.is_empty() {
        return Ok(());
    }
    let inputs =
        super::health_inputs::RuleInputs::load((write.transaction(), write.state()), from_ref(row))
            .await?;
    let reset_at = reads.reset_times.get(&row.id).copied();
    let reason = capture_reason(
        write,
        row,
        &reads,
        &CaptureContext {
            inputs: &inputs,
            now,
            period: None,
            update: reads.updates.get(&row.id),
            reset_at,
        },
    )
    .await?;
    GoalPeriodRepository::builder()
        .connection(write.transaction())
        .build()
        .update_many(
            &ids,
            space_goal_period::ActiveModel {
                health: Set(row.health.clone()),
                health_reason: Set(Some(reason)),
                ..Default::default()
            },
        )
        .await?;
    Ok(())
}

struct SnapshotCapture<'a> {
    row: space_goal::Model,
    now: DateTime<Utc>,
    inputs: super::health_inputs::RuleInputs,
    period: Option<&'a space_goal_period::Model>,
    update: Option<space_goal_update::Model>,
    reset_at: Option<DateTime<FixedOffset>>,
}

struct CaptureContext<'a> {
    inputs: &'a super::health_inputs::RuleInputs,
    now: DateTime<Utc>,
    period: Option<&'a space_goal_period::Model>,
    update: Option<&'a space_goal_update::Model>,
    reset_at: Option<DateTime<FixedOffset>>,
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
        let cap = capture_snapshot(write, row, period, &reads, now).await?;
        let mut active = period.clone().into_active_model();
        active.health = Set(cap.row.health.clone());
        let ctx = CaptureContext {
            inputs: &cap.inputs,
            now: cap.now,
            period: cap.period,
            update: cap.update.as_ref(),
            reset_at: cap.reset_at,
        };
        active.health_reason = Set(Some(capture_reason(write, &cap.row, &reads, &ctx).await?));
        GoalPeriodRepository::builder()
            .connection(write.transaction())
            .build()
            .update(active)
            .await?;
    }
    Ok(())
}

async fn capture_snapshot<'a>(
    write: &Write<'_>,
    row: &space_goal::Model,
    period: &'a space_goal_period::Model,
    reads: &UpdateReads,
    now: DateTime<Utc>,
) -> Result<SnapshotCapture<'a>, GoalError> {
    let mut snapshot = row.clone();
    if row.kind != "standing" {
        let inputs = super::health_inputs::RuleInputs::load(
            (write.transaction(), write.state()),
            from_ref(row),
        )
        .await?;
        return Ok(SnapshotCapture {
            row: snapshot,
            now,
            inputs,
            period: None,
            update: reads.updates.get(&row.id).cloned(),
            reset_at: reads.reset_times.get(&row.id).copied(),
        });
    }
    let at = period.due_at.to_utc();
    snapshot.state = period
        .finish_state
        .clone()
        .unwrap_or_else(|| "active".into());
    snapshot.terms_version =
        periods::terms_version_at(write.transaction(), row, period.due_at).await?;
    if let Some(since) = reads
        .periods
        .get(&row.id)
        .and_then(|rows| periods::run_active_since(rows, period))
    {
        snapshot.active_since = since;
    }
    let loaded = health::load_facts_at(write, &snapshot, period).await?;
    let latest = super::pursuit::latest_at(write.transaction(), &[row.id], at)
        .await?
        .pop();
    let derived = loaded.derive(
        &snapshot,
        latest.as_ref(),
        (at, write.task_settings().stalled_after),
    )?;
    snapshot.health = derived.health();
    snapshot.health_rules = derived.rules_json();
    let reset_at = loaded.reset_at(row.id);
    let update = loaded.update(row.id).cloned();
    Ok(SnapshotCapture {
        row: snapshot,
        now: at,
        inputs: loaded.inputs,
        period: Some(period),
        update,
        reset_at,
    })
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
    ctx: &CaptureContext<'_>,
) -> Result<String, GoalError> {
    if row.state != "active" {
        let state = MessageValue::Text(row.state.clone());
        return Ok(message!(messages, "goal-health-ended", state = state).english());
    }
    let rules: Vec<health::HealthRule> = row
        .health_rules
        .clone()
        .map(serde_json::from_value)
        .transpose()
        .map_err(anyhow::Error::from)?
        .unwrap_or_default();
    let contexts = super::health_reads::load(
        (write.transaction(), write.state(), None),
        from_ref(row),
        ctx.inputs,
        ctx.now,
    )
    .await?;
    let context = contexts
        .get(&row.id)
        .ok_or_else(|| anyhow::anyhow!("Missing snapshot health words"))?;
    if let Some(index) = context.reason_index(&rules, row) {
        if matches!(rules[index], health::HealthRule::Blocked) {
            return capture_block_reason(write, row, ctx.now, ctx.period.is_some()).await;
        }
        return Ok(context.reason(&rules[index]));
    }
    let pursuit = super::pursuit::latest_at(write.transaction(), &[row.id], ctx.now)
        .await?
        .pop()
        .filter(|p| p.ended_at.is_none());
    if let Some(update) = ctx.update.filter(|u| {
        health::update_matches_pursuit(u, pursuit.as_ref(), (ctx.now, ctx.period.is_some()))
            && health::update_is_current(u, ctx.reset_at)
    }) {
        return snapshot_statement(write, row, update).await;
    }
    if pursuit.is_some() {
        let day = match ctx.period {
            Some(period) => date_in_zone(period.due_at, &period.zone)?,
            None => match reads.next_due(row, write.state().read_time(), true)? {
                Some(due) => reads.due_day(row, due)?,
                None => return Ok(message!(messages, "goal-health-no-agent").english()),
            },
        };
        let date = MessageValue::Text(day);
        return Ok(message!(messages, "goal-health-update-due", date = date).english());
    }
    Ok(message!(messages, "goal-health-no-agent").english())
}

async fn capture_block_reason(
    write: &Write<'_>,
    row: &space_goal::Model,
    at: DateTime<Utc>,
    historical: bool,
) -> Result<String, GoalError> {
    if historical {
        return super::requests::block_reason_at(write.transaction(), row, at).await;
    }
    let now = super::health::now(write)?;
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
    Ok(super::requests::block_waiting_words(
        block.waits_on.name.clone(),
        block.needs.clone().unwrap_or_default(),
        (now - block.since.0).num_days().max(0),
    ))
}

pub(super) fn date_in_zone(at: DateTime<FixedOffset>, zone: &str) -> Result<String, GoalError> {
    let zoned = Timestamp::from_millisecond(at.timestamp_millis())
        .map_err(anyhow::Error::from)?
        .to_zoned_datetime(TimeZone::get(zone).map_err(anyhow::Error::from)?);
    let offset = FixedOffset::east_opt(zoned.offset().seconds())
        .ok_or_else(|| anyhow::anyhow!("Invalid stored goal zone offset"))?;
    Ok(at.with_timezone(&offset).format("%b %-d").to_string())
}

impl UpdateReads {
    fn due_day(
        &self,
        row: &space_goal::Model,
        due: DateTime<FixedOffset>,
    ) -> Result<String, GoalError> {
        let periods = self.active_rows(row);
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
