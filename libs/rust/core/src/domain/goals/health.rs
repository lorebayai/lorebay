use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::slice::from_ref;
use std::time::Duration;

use anyhow::Context;
use chrono::{DateTime, NaiveDate, Utc};
use lorebay_messages::message;
use sea_orm::{ActiveValue, DbErr, Set};
use serde::{Deserialize, Serialize};
use serde_json::json;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::check_state::FAILED;
use super::{GoalError, GoalHealthValue};
use crate::domain::key::{KeyKind, format_key};
use crate::domain::notification_reads::format_month_day;
use crate::domain::stored::stored_time;
use crate::entity::{
    space_goal, space_goal_period, space_goal_pursuit, space_goal_terms, space_goal_update,
};
use crate::messages;
use crate::repository::{
    CheckStanding, GoalFindingRepository, GoalTermCheckRepository, GoalTermsRepository,
    PersonRequestRepository,
};
use crate::{GOAL_HEALTH_CHANGED, RecordRef, Refs, Write, WriteOperation};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct HealthFacts<'a> {
    pub state: &'a str,
    pub deadline: Option<NaiveDate>,
    /// Since when nobody has pursued the goal, or none while an agent does.
    pub unpursued_since: Option<DateTime<Utc>>,
    pub spend: Option<(f64, f64)>,
    /// The goal's checks that a finding has set, in check order.
    pub standings: &'a [CheckStanding],
}

#[derive(Clone, Debug, Eq, Hash, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct Derived {
    pub rules: Vec<HealthRule>,
    pub ready: bool,
    pub fallback: Option<GoalHealthValue>,
    pub due_at: Option<DateTime<Utc>>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum HealthRule {
    Blocked,
    CheckFailed { number: i64, at: DateTime<Utc> },
    FailedInRow { number: i64 },
    NoCheckPassed,
    NoPursuer,
    OverBudget,
    PastDeadline,
    QuestionWaiting { request: Uuid },
    SilentPursuer,
    SpendAhead,
    UpdateMissing,
}

impl HealthRule {
    pub(super) const fn waits_for_first_due(self) -> bool {
        matches!(
            self,
            Self::FailedInRow { .. }
                | Self::NoCheckPassed
                | Self::QuestionWaiting { .. }
                | Self::SilentPursuer
                | Self::SpendAhead
        )
    }

    pub(super) const fn health(self) -> GoalHealthValue {
        match self {
            Self::Blocked => GoalHealthValue::BlockedGoal,
            Self::FailedInRow { .. }
            | Self::NoCheckPassed
            | Self::QuestionWaiting { .. }
            | Self::SilentPursuer
            | Self::SpendAhead
            | Self::NoPursuer => GoalHealthValue::AtRisk,
            Self::UpdateMissing => GoalHealthValue::UpdateMissing,
            Self::CheckFailed { .. } | Self::OverBudget | Self::PastDeadline => {
                GoalHealthValue::OffTrack
            }
        }
    }

    pub(super) fn reason(self, deadline: Option<NaiveDate>, today: NaiveDate, key: &str) -> String {
        match self {
            Self::CheckFailed { number, at } => format!(
                "{} failed · {}",
                format_key(KeyKind::Check, number),
                format_month_day(at.fixed_offset())
            ),
            Self::Blocked => String::new(),
            Self::NoPursuer => format!("No agent is working on {key}"),
            Self::FailedInRow { .. }
            | Self::NoCheckPassed
            | Self::QuestionWaiting { .. }
            | Self::SilentPursuer
            | Self::SpendAhead
            | Self::OverBudget => String::new(),
            Self::UpdateMissing => message!(messages, "goal-health-update-missing").english(),
            Self::PastDeadline => format!(
                "{} d past deadline",
                deadline.map_or(0, |date| (today - date).num_days())
            ),
        }
    }
}

pub(super) fn derive(
    facts: HealthFacts<'_>,
    today: NaiveDate,
    (now, stalled_after): (DateTime<Utc>, Duration),
) -> Derived {
    let mut rules = Vec::new();
    let mut pending = Vec::new();
    if facts.state == "active" {
        rules.extend(
            facts
                .standings
                .iter()
                .filter(|check| check.state == FAILED)
                .map(|check| HealthRule::CheckFailed {
                    number: check.number,
                    at: check.at.with_timezone(&Utc),
                }),
        );
        if facts
            .spend
            .is_some_and(|(total, budget)| super::spend::over_budget(total, budget))
        {
            rules.push(HealthRule::OverBudget);
        }
        if let Some(deadline) = facts.deadline {
            if today > deadline {
                rules.push(HealthRule::PastDeadline);
            } else if let Some(midnight) = deadline
                .succ_opt()
                .and_then(|date| date.and_hms_opt(0, 0, 0))
            {
                pending.push(midnight.and_utc());
            }
        }
        if let Some(since) = facts.unpursued_since {
            let due = since + stalled_after;
            if now >= due {
                rules.push(HealthRule::NoPursuer);
            } else {
                pending.push(due);
            }
        }
    }
    Derived {
        ready: false,
        fallback: None,
        rules,
        due_at: pending.into_iter().min(),
    }
}

/// Derives a goal's health; `standings` are those of this goal at `terms`.
pub(super) fn for_goal(
    row: &space_goal::Model,
    terms: &space_goal_terms::Model,
    (latest, waiting): (Option<&space_goal_pursuit::Model>, bool),
    (standings, spend): (&[CheckStanding], Option<(f64, f64)>),
    (now, stalled_after): (DateTime<Utc>, Duration),
) -> Derived {
    let active_since = row.active_since.with_timezone(&Utc);
    let unpursued_since = match latest {
        None => Some(active_since),
        Some(pursuit) => pursuit
            .ended_at
            .map(|ended| ended.with_timezone(&Utc).max(active_since)),
    };
    derive(
        HealthFacts {
            state: &row.state,
            deadline: terms
                .deadline
                .as_deref()
                .and_then(|date| NaiveDate::parse_from_str(date, "%Y-%m-%d").ok()),
            // A goal that waits for its owner needs no agent.
            unpursued_since: unpursued_since.filter(|_| !waiting),
            standings,
            spend,
        },
        now.date_naive(),
        (now, stalled_after),
    )
}

impl Derived {
    pub(super) fn health(&self) -> Option<String> {
        self.rules
            .iter()
            .filter(|rule| self.ready || !rule.waits_for_first_due())
            .map(|rule| rule.health())
            .chain(self.fallback)
            .max_by_key(|health| health.severity())
            .map(|health| health.as_str().to_owned())
    }

    pub(super) fn rules_json(&self) -> Option<serde_json::Value> {
        (!self.rules.is_empty()).then(|| json!(self.rules))
    }

    pub(super) fn set(&self, row: &mut space_goal::ActiveModel) {
        row.health = Set(self.health());
        row.health_rules = Set(self.rules_json());
        row.health_due_at = Set(self.due_at.map(|at| at.fixed_offset()));
    }
}

pub(super) fn apply(
    write: &mut Write<'_>,
    before: &space_goal::Model,
    row: &mut space_goal::ActiveModel,
    derived: Derived,
) -> Result<bool, GoalError> {
    let health = derived.health();
    let changed = before.health != health || before.health_rules != derived.rules_json();
    derived.set(row);
    if before.health != health {
        let operation = write
            .current_operation()
            .context("Missing goal operation")?;
        let after_state = match &row.state {
            ActiveValue::Set(state) | ActiveValue::Unchanged(state) => state,
            ActiveValue::NotSet => &before.state,
        };
        record_change(write, operation, before, after_state, &derived);
    }
    Ok(changed)
}

/// Records a goal's new health under an operation.
pub(super) fn record_change(
    write: &mut Write<'_>,
    operation: WriteOperation,
    before: &space_goal::Model,
    after_state: &str,
    derived: &Derived,
) {
    let refs = Refs::builder()
        .space_id(Some(before.space_id))
        .record(Some(
            RecordRef::builder()
                .kind("goal")
                .id(before.id)
                .key(format_key(KeyKind::Goal, before.number))
                .build(),
        ))
        .build();
    let mut metadata = BTreeMap::from([
        ("from".into(), json!(before.health)),
        ("to".into(), json!(derived.health())),
    ]);
    let failed: Vec<String> = derived
        .rules
        .iter()
        .filter_map(|rule| match rule {
            HealthRule::CheckFailed { number, .. } => Some(format_key(KeyKind::Check, *number)),
            _ => None,
        })
        .collect();
    if !failed.is_empty() {
        metadata.insert("failed_checks".into(), json!(failed));
    }
    if before.state == "active" && after_state == "active" && operation != WriteOperation::BlockGoal
    {
        metadata.insert("recipients".into(), json!([before.owner_person_id]));
    }
    write.record_kind_metadata(
        operation,
        GOAL_HEALTH_CHANGED,
        &before.tenant_id.to_string(),
        (vec![refs], metadata),
    );
}

pub(super) fn now(write: &Write<'_>) -> Result<DateTime<Utc>, GoalError> {
    Ok(stored_time(write.now_millis()?)?.with_timezone(&Utc))
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct LoadedFacts {
    terms: HashMap<Uuid, space_goal_terms::Model>,
    pub inputs: super::health_inputs::RuleInputs,
    settings: crate::TaskSettings,
    reset_times: HashMap<Uuid, DateTime<chrono::FixedOffset>>,
    standings: HashMap<Uuid, Vec<CheckStanding>>,
    waiting: BTreeSet<Uuid>,
    totals: HashMap<Uuid, HashMap<String, f64>>,
    periods: HashMap<Uuid, Vec<space_goal_period::Model>>,
    rests: HashMap<Uuid, DateTime<Utc>>,
    blocked: BTreeSet<Uuid>,
    updates: HashMap<Uuid, space_goal_update::Model>,
}

impl LoadedFacts {
    pub(super) fn reset_at(&self, goal: Uuid) -> Option<DateTime<chrono::FixedOffset>> {
        self.reset_times.get(&goal).copied()
    }

    pub(super) fn update(&self, goal: Uuid) -> Option<&space_goal_update::Model> {
        self.updates.get(&goal)
    }

    pub(super) fn snapshot_due(&self, goal: Uuid, now: DateTime<Utc>) -> bool {
        super::periods::snapshot_boundary(self.periods.get(&goal).map_or(&[][..], Vec::as_slice))
            .is_some_and(|at| at <= now)
    }

    fn period_slice(&self, goal: Uuid) -> &[space_goal_period::Model] {
        let all = self.periods.get(&goal).map_or(&[][..], Vec::as_slice);
        let Some(clock) = self.inputs.periods.get(&goal) else {
            return all;
        };
        let start = all.partition_point(|p| p.number < clock.first_number);
        let end = if self.inputs.as_of.is_some() {
            all.partition_point(|p| p.number <= clock.current.number)
        } else {
            all.len()
        };
        &all[start..end.max(start)]
    }

    pub(super) fn derive(
        &self,
        row: &space_goal::Model,
        latest: Option<&space_goal_pursuit::Model>,
        at: (DateTime<Utc>, Duration),
    ) -> Result<Derived, DbErr> {
        let terms = self
            .terms
            .get(&row.id)
            .ok_or_else(|| DbErr::RecordNotFound("Missing goal terms".into()))?;
        let spend = terms
            .budget_amount
            .zip(terms.budget_unit.as_ref())
            .and_then(|(budget, unit)| {
                self.totals
                    .get(&row.id)?
                    .get(&unit.to_lowercase())
                    .map(|total| (*total, budget))
            });
        let standings = self.standings.get(&row.id).map_or(&[][..], Vec::as_slice);
        let mut derived = for_goal(
            row,
            terms,
            (latest, self.waiting.contains(&row.id)),
            (standings, spend),
            at,
        );
        self.inputs.apply(
            (row, terms, latest.filter(|p| p.ended_at.is_none())),
            standings,
            (at.0, &self.settings),
            &mut derived,
        );
        let periods = self.period_slice(row.id);
        let update = self
            .updates
            .get(&row.id)
            .filter(|u| update_is_current(u, self.reset_times.get(&row.id).copied()));
        let historical = self.inputs.as_of.is_some();
        apply_periods(
            (periods, update),
            row,
            latest,
            (at.0, self.rests.get(&row.id).copied(), historical),
            &mut derived,
        );
        if row.state == "active" && self.blocked.contains(&row.id) {
            derived.rules.push(HealthRule::Blocked);
        }
        Ok(derived)
    }
}

pub(super) fn apply_periods(
    (periods, update): (
        &[space_goal_period::Model],
        Option<&space_goal_update::Model>,
    ),
    row: &space_goal::Model,
    latest: Option<&space_goal_pursuit::Model>,
    (now, rest_until, historical): (DateTime<Utc>, Option<DateTime<Utc>>, bool),
    derived: &mut Derived,
) {
    if row.state == "active" {
        let active = super::periods::active_periods(periods, row.active_since.with_timezone(&Utc));
        let update = update.filter(|u| {
            update_matches_pursuit(u, latest, (now, historical)) && u.created_at >= row.active_since
        });
        let ready = active.first().is_some_and(|p| p.due_at <= now);
        derived.ready = ready;
        derived.fallback = update
            .and_then(|u| super::words::enum_value(&u.health).ok())
            .or(ready.then_some(GoalHealthValue::OnTrack));
        let missed = active.iter().rev().find(|p| p.outcome.is_some());
        if rest_until.is_none_or(|until| now >= until)
            && let Some(period) = missed.filter(|p| p.outcome.as_deref() == Some("missing"))
            && (historical
                || latest
                    .is_some_and(|p| p.ended_at.is_none() && Some(p.started_at) <= period.ended_at))
            && update.is_none_or(|u| Some(u.created_at) < period.ended_at)
        {
            derived.rules.push(HealthRule::UpdateMissing);
        }
        derived.due_at = derived
            .due_at
            .into_iter()
            .chain(super::periods::next_boundary(periods, row, rest_until))
            .min();
    }
    derived.due_at = derived
        .due_at
        .into_iter()
        .chain(super::periods::snapshot_boundary(periods))
        .min();
}

pub(super) async fn load_facts(
    write: &Write<'_>,
    goals: &[space_goal::Model],
) -> Result<LoadedFacts, DbErr> {
    let now = now(write).map_err(|e| DbErr::Custom(e.to_string()))?;
    load_facts_with(write, goals, now, None).await
}

pub(super) async fn load_facts_at(
    write: &Write<'_>,
    goal: &space_goal::Model,
    period: &space_goal_period::Model,
) -> Result<LoadedFacts, DbErr> {
    load_facts_with(write, from_ref(goal), period.due_at.to_utc(), Some(period)).await
}

async fn load_facts_with(
    write: &Write<'_>,
    goals: &[space_goal::Model],
    now: DateTime<Utc>,
    period: Option<&space_goal_period::Model>,
) -> Result<LoadedFacts, DbErr> {
    let historical = period.is_some();
    let tx = write.transaction();
    let pairs: Vec<_> = goals
        .iter()
        .map(|row| (row.id, row.terms_version))
        .collect();
    let ids: Vec<_> = goals.iter().map(|row| row.id).collect();
    let terms = GoalTermsRepository::builder()
        .connection(tx)
        .build()
        .current_for(&pairs)
        .await?
        .into_iter()
        .map(|row| (row.goal_id, row))
        .collect();
    let standings = load_standings(write, &pairs, &ids, now).await?;
    let totals = load_spend_totals(tx, goals, now, historical).await?;
    let periods = load_periods(tx, &ids).await?;
    let updates = load_updates(tx, &ids, now, period).await?;
    let reset_times = check_reset_times(tx, &pairs).await?;
    let (rests, blocked) = load_goal_blocks(tx, &terms, &ids, (now, historical)).await?;
    Ok(LoadedFacts {
        inputs: if historical {
            super::health_inputs::RuleInputs::load_at((tx, write.state()), goals, now).await?
        } else {
            super::health_inputs::RuleInputs::load_live((tx, write.state()), goals, now).await?
        },
        settings: write.task_settings().clone(),
        rests,
        blocked,
        periods,
        updates,
        terms,
        reset_times,
        standings,
        totals,
        waiting: if historical {
            BTreeSet::new()
        } else {
            super::confirmation::waiting_goals(write, goals).await?
        },
    })
}

async fn load_periods(
    tx: &sea_orm::DatabaseTransaction,
    ids: &[Uuid],
) -> Result<HashMap<Uuid, Vec<space_goal_period::Model>>, DbErr> {
    let mut periods = HashMap::<_, Vec<_>>::new();
    for period in crate::repository::GoalPeriodRepository::builder()
        .connection(tx)
        .build()
        .for_goals(ids)
        .await?
    {
        periods.entry(period.goal_id).or_default().push(period);
    }
    Ok(periods)
}

async fn load_goal_blocks(
    tx: &sea_orm::DatabaseTransaction,
    terms: &HashMap<Uuid, space_goal_terms::Model>,
    ids: &[Uuid],
    (now, historical): (DateTime<Utc>, bool),
) -> Result<(HashMap<Uuid, DateTime<Utc>>, BTreeSet<Uuid>), DbErr> {
    // Past periods ignore acknowledgments: Blocked outranks Update missing, so stored health is the same.
    if historical {
        let rests = super::requests::rest_until_at(tx, terms, ids, now).await?;
        let blocked = rests.keys().copied().collect();
        return Ok((rests, blocked));
    }
    let blocks = PersonRequestRepository::builder()
        .connection(tx)
        .build()
        .open_blocks(ids, now)
        .await?;
    let rests = super::requests::block_rest_until(&blocks)?;
    let blocked = blocks.iter().map(|row| row.goal_id).collect();
    Ok((rests, blocked))
}

async fn load_updates(
    tx: &sea_orm::DatabaseTransaction,
    ids: &[Uuid],
    now: DateTime<Utc>,
    period: Option<&space_goal_period::Model>,
) -> Result<HashMap<Uuid, space_goal_update::Model>, DbErr> {
    let repo = crate::repository::GoalUpdateRepository::builder()
        .connection(tx)
        .build();
    let mut rows = match period {
        Some(_) => repo.latest_through(ids, now).await?,
        None => repo.latest_for(ids).await?,
    };
    if let Some(period) = period.filter(|p| p.outcome.as_deref() == Some("closed"))
        && let Some(closing) = repo
            .for_periods((period.tenant_id, period.goal_id), &[period.id])
            .await?
            .into_iter()
            .max_by_key(|u| (u.created_at, u.id))
    {
        rows.retain(|u| u.goal_id != period.goal_id);
        rows.push(closing);
    }
    Ok(rows.into_iter().map(|u| (u.goal_id, u)).collect())
}

/// Loads the latest `made_at` among terms versions that changed any check in the goal's history.
pub(super) async fn check_reset_times(
    tx: &sea_orm::DatabaseTransaction,
    pairs: &[(Uuid, i64)],
) -> Result<HashMap<Uuid, DateTime<chrono::FixedOffset>>, DbErr> {
    if pairs.is_empty() {
        return Ok(HashMap::new());
    }
    let wording_pairs = GoalTermCheckRepository::builder()
        .connection(tx)
        .build()
        .latest_wording_versions(pairs)
        .await?;
    if wording_pairs.is_empty() {
        return Ok(HashMap::new());
    }
    let terms = GoalTermsRepository::builder()
        .connection(tx)
        .build()
        .current_for(&wording_pairs)
        .await?;
    Ok(terms
        .into_iter()
        .map(|row| (row.goal_id, row.made_at))
        .collect())
}

/// Whether `update` was posted at or after the latest check wording change.
pub(super) fn update_is_current(
    update: &space_goal_update::Model,
    reset_at: Option<DateTime<chrono::FixedOffset>>,
) -> bool {
    reset_at.is_none_or(|at| update.created_at >= at)
}

/// Whether `update` counts toward health for `pursuit` at `now`, allowing a historical grace close.
pub(super) fn update_matches_pursuit(
    update: &space_goal_update::Model,
    pursuit: Option<&space_goal_pursuit::Model>,
    (now, historical): (DateTime<Utc>, bool),
) -> bool {
    // A grace-period closing update counts even when it also ended the pursuit with a stop reason.
    (historical && update.created_at > now)
        || (pursuit.is_some_and(|p| p.ended_at.is_none() && p.id == update.pursuit_id)
            && update.stopped_reason.is_none())
}

async fn load_spend_totals(
    tx: &sea_orm::DatabaseTransaction,
    goals: &[space_goal::Model],
    now: DateTime<Utc>,
    historical: bool,
) -> Result<HashMap<Uuid, HashMap<String, f64>>, DbErr> {
    let mut by_tenant = HashMap::<_, Vec<_>>::new();
    for goal in goals {
        by_tenant
            .entry(goal.tenant_id)
            .or_default()
            .push(goal.clone());
    }
    let mut totals = HashMap::<_, HashMap<_, _>>::new();
    for rows in by_tenant.into_values() {
        for (goal, unit, amount) in super::spend::scoped_totals(tx, &rows, now, historical).await? {
            totals.entry(goal).or_default().insert(unit, amount);
        }
    }
    Ok(totals)
}

pub(super) fn reason_rule(
    rules: &[HealthRule],
    health: Option<&str>,
    ready: bool,
) -> Option<usize> {
    rules
        .iter()
        .position(|r| Some(r.health().as_str()) == health && (ready || !r.waits_for_first_due()))
}

async fn load_standings(
    write: &Write<'_>,
    pairs: &[(Uuid, i64)],
    ids: &[Uuid],
    now: DateTime<Utc>,
) -> Result<HashMap<Uuid, Vec<CheckStanding>>, DbErr> {
    let tx = write.transaction();
    let bounds = super::periods::finding_bounds(tx, ids, now).await?;
    let mut standings = HashMap::<_, Vec<_>>::new();
    for check in GoalFindingRepository::builder()
        .connection(tx)
        .build()
        .states_at(pairs, &bounds)
        .await?
    {
        standings.entry(check.goal_id).or_default().push(check);
    }
    Ok(standings)
}
