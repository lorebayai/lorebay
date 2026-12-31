use std::collections::{BTreeMap, BTreeSet};
use std::mem::take;
use std::slice::from_ref;

use chrono::{DateTime, Utc};
use lorebay_messages::{Value as MessageValue, message};
use sea_orm::{IntoActiveModel, Set};
use serde_json::json;
use uuid::Uuid;

use super::change::{draft, require_state};
use super::findings::{check_by_reference, readable_goal};
use super::input::invalid;
use super::pursuit::{end_pursuits, enter, latest_row, update_goal};
use super::rounds::{
    PursuerAction, clean_headline, clean_optional_round_text, clean_round_text, require_pursuer,
};
use super::{
    GoalError, GoalHealthValue, GoalUpdateCounts, NewGoalUpdate, PursuitTarget, RecordedGoalUpdate,
    health, periods,
};
use crate::domain::id::primary_key;
use crate::domain::stored::{require_stored_id, stored_time};
use crate::domain::suggestions::next_unread_back_suggestion;
use crate::domain::task_input::validate_one_line;
use crate::domain::task_links::tasks_by_reference;
use crate::entity::{
    space_goal, space_goal_period, space_goal_pursuit, space_goal_update, space_goal_update_result,
};
use crate::operation::object_refs;
use crate::repository::{
    GoalCheckRepository, GoalFindingRepository, GoalRoundRepository, GoalUpdateRepository,
    GoalUpdateResultRepository, TaskRepository, TaskResultRepository,
};
use crate::{
    CallTarget, Caller, GOAL_UPDATE_ADDED, LibraryState, StoredReason, TargetKind, TextSanitizer,
    TextSettings, Write, WriteOperation, messages,
};

/// Records an update from the goal's current pursuer, closing its earliest open period.
pub async fn add_goal_update(
    write: &mut Write<'_>,
    caller: &Caller,
    target: PursuitTarget<'_>,
    input: NewGoalUpdate,
) -> Result<RecordedGoalUpdate, GoalError> {
    let (space, row) = enter(write, caller, target, WriteOperation::AddGoalUpdate).await?;
    require_state(write, &row).await?;
    let pursuit = require_pursuer(write, caller, (&row, PursuerAction::Updates)).await?;
    let mut input = clean(input, &write.state().settings().core.texts)?;
    resolve_verified(write, &row, &mut input).await?;
    let results = resolve_results(write, &row, &input).await?;
    let now = health::now(write)?;
    let counts = counts(write, &row).await?;
    let rest = super::requests::rest_until(write.transaction(), &[row.id], now)
        .await?
        .remove(&row.id);
    while periods::advance(write, &row, now, rest).await? {
        capture_elapsed_period(write, &row, now).await?;
    }
    let all = periods::health_rows(write.transaction(), &[row.id], now).await?;
    let active = periods::active_periods(&all, row.active_since.with_timezone(&Utc));
    let period = active
        .iter()
        .copied()
        .find(|p| p.outcome.is_none())
        .or_else(|| active.last().copied())
        .ok_or_else(|| anyhow::anyhow!("Missing goal update period"))?;
    let (update, base) = write_report(
        write,
        caller,
        (&row, &pursuit.row),
        (period, &mut input),
        results,
    )
    .await?;
    let latest = latest_row(write, row.id).await?;
    let updated = update_goal(write, &base, latest.as_ref(), now).await?;
    let rendered = super::read::render(
        (write.transaction(), write.state(), caller),
        updated.clone(),
        &space,
        None,
    )
    .await?;
    let mut answer = answer(
        &updated,
        &rendered,
        (
            update.id,
            period,
            input.health.unwrap_or(GoalHealthValue::OnTrack),
        ),
        counts,
    )?;
    answer.period = periods::report_number(write.transaction(), row.id, period, now).await?;
    answer.next =
        next_unread_back_suggestion(write.state(), write.transaction(), caller, &updated).await?;
    save_answer(write, caller, (&updated, update), (&input, &answer)).await?;
    Ok(answer)
}

pub(super) async fn capture_elapsed_period(
    write: &Write<'_>,
    row: &space_goal::Model,
    now: DateTime<Utc>,
) -> Result<(), GoalError> {
    let latest = latest_row(write, row.id).await?;
    let loaded = health::load_facts(write, from_ref(row)).await?;
    let derived = loaded.derive(
        row,
        latest.as_ref(),
        (now, write.task_settings().stalled_after),
    )?;
    let mut snapshot = row.clone();
    snapshot.health = derived.health();
    snapshot.health_rules = derived.rules_json();
    super::update_reads::capture(write, &snapshot, now).await
}

/// Replays the original answer after checking current access to the goal.
pub async fn read_goal_update(
    state: &LibraryState,
    caller: &Caller,
    goal: &str,
    id: Uuid,
) -> Result<RecordedGoalUpdate, GoalError> {
    state
        .run_read(
            caller,
            "get_goal",
            CallTarget::Object(TargetKind::Goal, goal),
            async |handle| {
                let (row, _) = readable_goal(handle, caller, goal).await?;
                let update = GoalUpdateRepository::builder()
                    .connection(handle.transaction())
                    .build()
                    .by_id(id)
                    .await?
                    .filter(|update| update.goal_id == row.id)
                    .ok_or(GoalError::NotFound)?;
                Ok(serde_json::from_value(update.answer).map_err(anyhow::Error::from)?)
            },
        )
        .await
}

fn clean(mut input: NewGoalUpdate, limits: &TextSettings) -> Result<NewGoalUpdate, GoalError> {
    if input.headline.as_ref().is_none_or(|h| h.trim().is_empty()) || input.health.is_none() {
        return Err(invalid(
            "update",
            message!(messages, "core-validation-failed-goal-update-required"),
        ));
    }
    if !matches!(
        input.health,
        Some(GoalHealthValue::OnTrack | GoalHealthValue::AtRisk | GoalHealthValue::OffTrack)
    ) || (input.done && input.stopped.is_some())
    {
        return Err(invalid(
            "update",
            message!(messages, "core-validation-failed-goal-update-fields"),
        ));
    }
    let mut sanitizer = TextSanitizer::new();
    input.headline = Some(clean_headline(
        input.headline.take().unwrap_or_default(),
        &mut sanitizer,
        limits.title,
    )?);
    input.plan = clean_optional_round_text(input.plan, "plan".into(), &mut sanitizer)?;
    input.remaining =
        clean_optional_round_text(input.remaining, "remaining".into(), &mut sanitizer)?;
    input.next = clean_optional_round_text(input.next, "next".into(), &mut sanitizer)?;
    input.stopped = clean_optional_round_text(input.stopped, "stopped".into(), &mut sanitizer)?;
    if let Some(reason) = &input.stopped {
        validate_one_line(reason, limits.reason)
            .map_err(|error| invalid("stopped", error.message()))?;
    }
    for (index, verified) in input.verified.iter_mut().enumerate() {
        verified.text = clean_round_text(
            take(&mut verified.text),
            format!("verified.{index}.text"),
            &mut sanitizer,
        )?;
    }
    check_update_length(&input, limits.note)?;
    Ok(input)
}

fn check_update_length(input: &NewGoalUpdate, limit: usize) -> Result<(), GoalError> {
    let chars = [
        &input.headline,
        &input.plan,
        &input.remaining,
        &input.next,
        &input.stopped,
    ]
    .into_iter()
    .flatten()
    .map(|text| text.chars().count())
    .sum::<usize>()
        + input
            .verified
            .iter()
            .map(|item| item.text.chars().count())
            .sum::<usize>();
    if chars > limit {
        let to_num = |value: usize| MessageValue::Number(i64::try_from(value).unwrap_or(i64::MAX));
        return Err(invalid(
            "update",
            message!(
                messages,
                "core-validation-failed-goal-update-too-long",
                count = to_num(chars),
                limit = to_num(limit),
            ),
        ));
    }
    Ok(())
}

async fn resolve_verified(
    write: &Write<'_>,
    row: &space_goal::Model,
    input: &mut NewGoalUpdate,
) -> Result<(), GoalError> {
    let draft = draft(write.transaction(), row).await?;
    let checks = GoalCheckRepository::builder()
        .connection(write.transaction())
        .build()
        .for_goal(row.id)
        .await?;
    for verified in &mut input.verified {
        verified.check =
            check_by_reference(row, &draft, &checks, &verified.check, "verified.check")?
                .1
                .check_id
                .to_string();
    }
    Ok(())
}

async fn resolve_results(
    write: &Write<'_>,
    row: &space_goal::Model,
    input: &NewGoalUpdate,
) -> Result<Vec<(Uuid, i64)>, GoalError> {
    let refs: Vec<_> = input.results.iter().map(|r| r.task.clone()).collect();
    let tasks = tasks_by_reference(write.transaction(), &row.space_id.to_string(), &refs).await?;
    let ids: Vec<_> = tasks.iter().flatten().map(|t| t.id).collect();
    let results = TaskResultRepository::builder()
        .connection(write.transaction())
        .build()
        .for_tasks(&ids)
        .await?;
    input
        .results
        .iter()
        .zip(tasks)
        .enumerate()
        .map(|(index, (item, task))| {
            let task = task.filter(|t| t.goal_id == Some(row.id)).ok_or_else(|| {
                invalid(
                    format!("results.{index}.task"),
                    message!(messages, "core-validation-failed-goal-update-result"),
                )
            })?;
            if item.version < 1
                || !results
                    .iter()
                    .any(|r| r.task_id == task.id && r.version == item.version)
            {
                return Err(invalid(
                    format!("results.{index}.version"),
                    message!(messages, "core-validation-failed-goal-update-result"),
                ));
            }
            Ok((task.id, item.version))
        })
        .collect()
}

async fn insert(
    write: &Write<'_>,
    row: &space_goal::Model,
    (pursuit, agent, caller): (Uuid, Uuid, &Caller),
    period: &space_goal_period::Model,
    input: &NewGoalUpdate,
) -> Result<space_goal_update::Model, GoalError> {
    Ok(GoalUpdateRepository::builder()
        .connection(write.transaction())
        .build()
        .insert(space_goal_update::ActiveModel {
            id: Set(primary_key()),
            tenant_id: Set(row.tenant_id),
            space_id: Set(row.space_id),
            goal_id: Set(row.id),
            pursuit_id: Set(pursuit),
            agent_id: Set(agent),
            sponsor_person_id: Set(require_stored_id(caller.person_id())?),
            period_id: Set(period.id),
            headline: Set(input.headline.clone().unwrap_or_default()),
            health: Set(serde_json::to_value(input.health)
                .map_err(anyhow::Error::from)?
                .as_str()
                .unwrap_or_default()
                .to_owned()),
            plan: Set(input.plan.clone()),
            verified: Set(json!(input.verified)),
            remaining: Set(input.remaining.clone()),
            next: Set(input.next.clone()),
            done: Set(input.done),
            stopped_reason: Set(input.stopped.clone()),
            spend_report_id: Set(None),
            answer: Set(json!({})),
            created_at: Set(stored_time(write.now_millis()?)?),
        })
        .await?)
}

async fn link_results(
    write: &Write<'_>,
    update: Uuid,
    results: Vec<(Uuid, i64)>,
) -> Result<(), GoalError> {
    let rows = results
        .into_iter()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .map(|(task, version)| space_goal_update_result::ActiveModel {
            update_id: Set(update),
            task_id: Set(task),
            version: Set(version),
        })
        .collect();
    GoalUpdateResultRepository::builder()
        .connection(write.transaction())
        .build()
        .insert_many(rows)
        .await?;
    Ok(())
}

async fn counts(write: &Write<'_>, row: &space_goal::Model) -> Result<GoalUpdateCounts, GoalError> {
    let previous = GoalUpdateRepository::builder()
        .connection(write.transaction())
        .build()
        .latest_for(&[row.id])
        .await?;
    let since = previous
        .first()
        .map_or(row.active_since, |u| u.created_at.max(row.active_since));
    let tx = write.transaction();
    let results = TaskResultRepository::builder()
        .connection(tx)
        .build()
        .counts_since_goals(row.tenant_id, &[(row.id, since)])
        .await?;
    Ok(GoalUpdateCounts {
        results: results.get(&row.id).copied().unwrap_or(0),
        tasks_ended: TaskRepository::builder()
            .connection(tx)
            .build()
            .ended_since(row.id, since)
            .await?,
        findings: GoalFindingRepository::builder()
            .connection(tx)
            .build()
            .count_since(row.id, since)
            .await?,
        rounds: GoalRoundRepository::builder()
            .connection(tx)
            .build()
            .count_since(row.id, since)
            .await?,
    })
}

fn answer(
    row: &space_goal::Model,
    goal: &super::Goal,
    (id, period, stated): (Uuid, &space_goal_period::Model, GoalHealthValue),
    counts: GoalUpdateCounts,
) -> Result<RecordedGoalUpdate, GoalError> {
    let mut fired = goal
        .health
        .fired
        .iter()
        .filter(|rule| rule.health.severity() > stated.severity())
        .cloned()
        .collect::<Vec<_>>();
    let rules: Vec<health::HealthRule> = row
        .health_rules
        .clone()
        .map(serde_json::from_value)
        .transpose()
        .map_err(anyhow::Error::from)?
        .unwrap_or_default();
    if let Some(health) = goal
        .health
        .health
        .filter(|health| health.severity() > stated.severity())
        && rules.iter().any(|rule| rule.health() == health)
    {
        fired.insert(
            0,
            super::GoalHealthReason {
                health,
                reason: goal.health.reason.clone(),
            },
        );
    }
    Ok(RecordedGoalUpdate {
        next: None,
        id,
        period: period.number,
        counts,
        fired,
        next_update_due: goal.next_update_due,
    })
}

async fn write_report(
    write: &mut Write<'_>,
    caller: &Caller,
    (row, pursuit): (&space_goal::Model, &space_goal_pursuit::Model),
    (period, input): (&space_goal_period::Model, &mut NewGoalUpdate),
    results: Vec<(Uuid, i64)>,
) -> Result<(space_goal_update::Model, space_goal::Model), GoalError> {
    let now = health::now(write)?;
    let mut update = insert(
        write,
        row,
        (pursuit.id, pursuit.agent_id, caller),
        period,
        input,
    )
    .await?;
    link_results(write, update.id, results).await?;
    if period.outcome.is_none() {
        let close = periods::close_time(write, row, now).await?;
        periods::settle(write, period, "closed", close).await?;
        let mut closed = period.clone();
        closed.outcome = Some("closed".into());
        periods::finish_result(write, row, &closed).await?;
    }
    let mut base = row.clone();
    if let Some(spend) = input.spend.take() {
        let (report, spent) = super::spend::record(
            write,
            caller,
            (row, None),
            spend,
            super::spend::SpendSource::Update,
        )
        .await?;
        base = spent;
        let mut active = update.clone().into_active_model();
        active.spend_report_id = Set(Some(report.id));
        update = GoalUpdateRepository::builder()
            .connection(write.transaction())
            .build()
            .update(active)
            .await?;
    }
    if let Some(stopped) = input.stopped.as_ref() {
        let reason = StoredReason::Words(stopped.clone());
        end_pursuits(
            write,
            &caller.tenant_id,
            &BTreeMap::from([(&reason, vec![pursuit])]),
            now,
        )
        .await?;
    }
    Ok((update, base))
}

async fn save_answer(
    write: &mut Write<'_>,
    caller: &Caller,
    (row, update): (&space_goal::Model, space_goal_update::Model),
    (input, answer): (&NewGoalUpdate, &RecordedGoalUpdate),
) -> Result<(), GoalError> {
    let mut active = update.into_active_model();
    active.answer = Set(serde_json::to_value(answer).map_err(anyhow::Error::from)?);
    GoalUpdateRepository::builder()
        .connection(write.transaction())
        .build()
        .update(active)
        .await?;
    write.record_kind_metadata(
        WriteOperation::AddGoalUpdate,
        GOAL_UPDATE_ADDED,
        &caller.tenant_id,
        (
            vec![object_refs("goal", row.id, Some(row.space_id))],
            [
                ("update_id".into(), json!(answer.id)),
                ("headline".into(), json!(input.headline)),
                ("stated_health".into(), json!(input.health)),
                ("health".into(), json!(row.health)),
            ]
            .into(),
        ),
    );
    Ok(())
}
