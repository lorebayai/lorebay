use std::collections::{BTreeMap, HashMap, HashSet};
use std::mem::take;

use chrono::{DateTime, Utc};
use lorebay_messages::{Value as MessageValue, message};
use sea_orm::{DatabaseTransaction, Set};
use serde_json::json;
use uuid::Uuid;

use super::change::{draft, goal_key, require_state};
use super::findings::{
    FindingInput, check_by_reference, evidence_version, readable_goal,
    record_findings as record_goal_findings, recorded_many,
};
use super::health;
use super::input::invalid;
use super::pursuit::{Pursuit, PursuitTarget, enter, latest_pursuit, update_goal};
use super::{GoalError, NewRound, NewRoundFinding, NewRoundFound, NewRoundUsed, RecordedRound};
use crate::domain::agent_file_links::LinkAddress;
use crate::domain::id::primary_key;
use crate::domain::key::{KeyKind, format_key};
use crate::domain::space_access::AuthorizedSpace;
use crate::domain::stored::require_stored_id;
use crate::domain::suggestions::next_unread_back_suggestion;
use crate::domain::suggestions::read_back_goal_suggestions;
use crate::domain::task_input::validate_one_line;
use crate::domain::task_links::tasks_by_reference;
use crate::domain::task_result_sections::DecisionInput;
use crate::entity::{
    space, space_goal, space_goal_finding, space_goal_pursuit, space_goal_round,
    space_goal_round_decision, space_goal_round_found, space_task,
};
use crate::operation::object_refs;
use crate::repository::{
    GoalCheckRepository, GoalFindingRepository, GoalPlanItemRepository,
    GoalRoundDecisionRepository, GoalRoundFoundRepository, GoalRoundRepository, SpaceRepository,
    TaskRepository, TaskResultRepository,
};
use crate::{
    CallTarget, Caller, LibraryState, TargetKind, TextSanitizer, Write, WriteOperation, messages,
};

#[derive(Clone, Copy, Debug)]
pub(super) enum PursuerAction {
    Blocks,
    Plan,
    Rounds,
    Updates,
}

impl PursuerAction {
    const fn kind(self) -> &'static str {
        match self {
            Self::Blocks => "blocks",
            Self::Plan => "plan",
            Self::Rounds => "rounds",
            Self::Updates => "updates",
        }
    }
}

#[derive(Default)]
pub(in crate::domain) struct UsedResults {
    count: usize,
    pub result_ids: Vec<Uuid>,
    pub task_ids: Vec<Uuid>,
}

struct CleanedRound {
    headline: String,
    plan_read_back: Option<String>,
    decisions: Vec<DecisionInput>,
    found: Vec<NewRoundFound>,
}

/// Records one round of work on an active goal from its current pursuing agent.
pub async fn add_round(
    write: &mut Write<'_>,
    caller: &Caller,
    target: PursuitTarget<'_>,
    input: NewRound,
) -> Result<RecordedRound, GoalError> {
    if !input.read_backs.is_empty()
        && !write
            .state()
            .settings()
            .released
            .contains(crate::SUGGESTIONS_SURFACE)
    {
        return Err(Box::new(crate::SuggestionError::Unsupported).into());
    }
    let (space, row) = enter(write, caller, target, WriteOperation::AddRound).await?;
    require_state(write, &row).await?;
    let pursuit = require_pursuer(write, caller, (&row, PursuerAction::Rounds)).await?;
    let number = GoalRoundRepository::builder()
        .connection(write.transaction())
        .build()
        .latest_number(row.id)
        .await?
        + 1;
    let mut cleaned = clean_round(
        (&row, &write.state().settings().core.texts),
        number,
        (input.headline, input.plan_read_back),
        input.decisions,
        input.found,
    )?;
    let used_results = resolve_round_used(write.transaction(), &row, &input.used).await?;
    let now = health::now(write)?;
    apply_round_read_backs(write, caller, &row, input.read_backs, now).await?;
    let decisions = take(&mut cleaned.decisions);
    let round = insert_round(write, caller, (&row, &pursuit.row, number), cleaned, now).await?;
    mark_used_results(write, pursuit.row.agent_id, &used_results.result_ids, now).await?;
    let goal = (&row, &pursuit.row);
    let (findings, synced) =
        record_findings(write, (caller, &space), goal, round.id, input.findings).await?;
    insert_decisions(write, &row, round.id, decisions).await?;
    // Refresh once after both inputs so one round emits only one crossing line.
    let updated = apply_round_health(
        write,
        caller,
        (&row, &pursuit, round.id, synced.columns, now),
        input.spend,
    )
    .await?;
    record_round_event(write, caller, &row, &round, (&findings, &used_results));
    let at = (write.transaction(), write.state());
    let next =
        next_unread_back_suggestion(write.state(), write.transaction(), caller, &updated).await?;
    let rendered = recorded_many(at, caller, updated, &space, findings).await?;
    Ok(RecordedRound {
        id: round.id,
        number: round.number,
        findings: rendered,
        next,
    })
}

async fn apply_round_health(
    write: &mut Write<'_>,
    caller: &Caller,
    (row, pursuit, round_id, columns, now): (
        &space_goal::Model,
        &Pursuit,
        Uuid,
        Option<super::confirmation::ConfirmationColumns>,
        DateTime<Utc>,
    ),
    spend: Option<super::spend::SpendInput>,
) -> Result<space_goal::Model, GoalError> {
    match spend {
        Some(spend) => Ok(super::spend::record(
            write,
            caller,
            (row, columns),
            spend,
            super::spend::SpendSource::Round(round_id),
        )
        .await?
        .1),
        None => match columns {
            Some(delta) => {
                let (facts, active) = delta.apply(row);
                super::pursuit::apply_health(write, (row, active, &facts), Some(&pursuit.row), now)
                    .await
            }
            None => update_goal(write, row, Some(&pursuit.row), now).await,
        },
    }
}

async fn apply_round_read_backs(
    write: &mut Write<'_>,
    caller: &Caller,
    row: &space_goal::Model,
    read_backs: Vec<super::NewRoundReadBack>,
    now: DateTime<Utc>,
) -> Result<(), GoalError> {
    if read_backs.is_empty() {
        return Ok(());
    }
    read_back_goal_suggestions(write, caller, row, read_backs, now.fixed_offset())
        .await
        .map_err(Box::new)?;
    Ok(())
}

/// Reads a recorded round with its findings as they stand, as a repeated write answers.
pub async fn read_round(
    state: &LibraryState,
    caller: &Caller,
    goal: &str,
    round: Uuid,
) -> Result<RecordedRound, GoalError> {
    state
        .run_read(
            caller,
            "get_goal",
            CallTarget::Object(TargetKind::Goal, goal),
            async |handle| {
                let tx = handle.transaction();
                let (row, space) = readable_goal(handle, caller, goal).await?;
                let round = GoalRoundRepository::builder()
                    .connection(tx)
                    .build()
                    .by_id(round)
                    .await?
                    .filter(|round| round.goal_id == row.id)
                    .ok_or(GoalError::NotFound)?;
                let findings = GoalFindingRepository::builder()
                    .connection(tx)
                    .build()
                    .for_round(round.id)
                    .await?;
                let next = next_unread_back_suggestion(state, tx, caller, &row).await?;
                let rendered = recorded_many((tx, state), caller, row, &space, findings).await?;
                Ok(RecordedRound {
                    id: round.id,
                    number: round.number,
                    findings: rendered,
                    next,
                })
            },
        )
        .await
}

pub(super) async fn require_pursuer(
    write: &Write<'_>,
    caller: &Caller,
    (row, action): (&space_goal::Model, PursuerAction),
) -> Result<Pursuit, GoalError> {
    let key = goal_key(row);
    let at = (write.transaction(), write.state());
    let pursuit = latest_pursuit(at, caller, row.id)
        .await?
        .filter(|pursuit| pursuit.row.ended_at.is_none())
        .ok_or_else(|| {
            GoalError::NotPursuer(message!(
                messages,
                "goal-not-pursuer-nobody",
                goal = MessageValue::Text(key.clone()),
            ))
        })?;
    if caller.agent_id() != Some(pursuit.row.agent_id) {
        return Err(GoalError::NotPursuer(message!(
            messages,
            "goal-not-pursuer-only",
            action = MessageValue::Text(action.kind().to_owned()),
            agent = MessageValue::Text(pursuit.agent.name),
            goal = MessageValue::Text(key),
        )));
    }
    Ok(pursuit)
}

fn clean_round(
    (row, limits): (&space_goal::Model, &crate::TextSettings),
    number: i64,
    (headline, plan_read_back): (String, Option<String>),
    decisions: Vec<DecisionInput>,
    found: Vec<NewRoundFound>,
) -> Result<CleanedRound, GoalError> {
    let mut sanitizer = TextSanitizer::new();
    let headline = clean_headline(headline, &mut sanitizer, limits.title)?;
    let plan_read_back = clean_read_back(plan_read_back, &mut sanitizer, limits.note)?;
    let mut total_chars = headline.chars().count() + char_len(plan_read_back.as_deref());
    let decisions = clean_decisions(decisions, &mut total_chars, &mut sanitizer)?;
    let found = clean_found(found, &mut total_chars, &mut sanitizer, limits.link_address)?;
    if total_chars > limits.note {
        let to_num = |value: usize| MessageValue::Number(i64::try_from(value).unwrap_or(i64::MAX));
        return Err(invalid(
            "round",
            message!(
                messages,
                "core-validation-failed-goal-round-too-long",
                goal = MessageValue::Text(goal_key(row)),
                number = MessageValue::Count(number),
                count = to_num(total_chars),
                limit = to_num(limits.note),
            ),
        ));
    }
    Ok(CleanedRound {
        headline,
        plan_read_back,
        decisions,
        found,
    })
}

fn clean_read_back(
    read_back: Option<String>,
    sanitizer: &mut TextSanitizer,
    limit: usize,
) -> Result<Option<String>, GoalError> {
    let Some(mut text) = read_back else {
        return Ok(None);
    };
    if text.contains('\0') {
        return Err(invalid(
            "plan_read_back",
            message!(messages, "core-validation-failed-nul-byte"),
        ));
    }
    sanitizer.clean(&mut text, "plan_read_back");
    validate_one_line(&text, limit).map_err(|error| {
        invalid(
            "plan_read_back",
            if matches!(error, crate::TaskTextError::TooLong(_)) {
                error.message()
            } else {
                message!(messages, "core-validation-failed-goal-read-back-line")
            },
        )
    })?;
    Ok(Some(text))
}

pub(super) fn clean_headline(
    mut headline: String,
    sanitizer: &mut TextSanitizer,
    limit: usize,
) -> Result<String, GoalError> {
    if headline.contains('\0') {
        return Err(invalid(
            "headline",
            message!(messages, "core-validation-failed-nul-byte"),
        ));
    }
    sanitizer.clean(&mut headline, "headline");
    if headline.trim().is_empty() {
        return Err(invalid(
            "headline",
            message!(
                messages,
                "core-validation-failed-goal-round-headline-required"
            ),
        ));
    }
    validate_one_line(&headline, limit).map_err(|error| invalid("headline", error.message()))?;
    Ok(headline)
}

fn clean_decisions(
    items: Vec<DecisionInput>,
    total_chars: &mut usize,
    sanitizer: &mut TextSanitizer,
) -> Result<Vec<DecisionInput>, GoalError> {
    let mut cleaned = Vec::with_capacity(items.len());
    for (idx, item) in items.into_iter().enumerate() {
        let choice = clean_round_text(item.choice, format!("decisions.{idx}.choice"), sanitizer)?;
        let reason =
            clean_optional_round_text(item.reason, format!("decisions.{idx}.reason"), sanitizer)?;
        let alternatives_ruled_out = clean_optional_round_text(
            item.alternatives_ruled_out,
            format!("decisions.{idx}.alternatives_ruled_out"),
            sanitizer,
        )?;
        let dead_ends = clean_optional_round_text(
            item.dead_ends,
            format!("decisions.{idx}.dead_ends"),
            sanitizer,
        )?;
        *total_chars += choice.chars().count()
            + char_len(reason.as_deref())
            + char_len(alternatives_ruled_out.as_deref())
            + char_len(dead_ends.as_deref());
        cleaned.push(DecisionInput {
            choice,
            reason,
            alternatives_ruled_out,
            dead_ends,
        });
    }
    Ok(cleaned)
}

fn clean_found(
    items: Vec<NewRoundFound>,
    total_chars: &mut usize,
    sanitizer: &mut TextSanitizer,
    link_limit: usize,
) -> Result<Vec<NewRoundFound>, GoalError> {
    let mut cleaned = Vec::with_capacity(items.len());
    for (idx, item) in items.into_iter().enumerate() {
        let words = clean_round_text(item.words, format!("found.{idx}.words"), sanitizer)?;
        let evidence_link = item
            .evidence_link
            .map(|link| {
                let field = format!("found.{idx}.evidence_link");
                let parsed = LinkAddress::try_from(link)
                    .map_err(|error| invalid(field.clone(), error.message()))?;
                crate::check_bytes(parsed.as_str(), link_limit).map_err(|over| {
                    invalid(
                        field,
                        super::super::AgentFileTextError::TooManyBytes(over).message(),
                    )
                })?;
                Ok::<_, GoalError>(String::from(parsed))
            })
            .transpose()?;
        *total_chars += words.chars().count() + char_len(evidence_link.as_deref());
        cleaned.push(NewRoundFound {
            words,
            evidence_link,
        });
    }
    Ok(cleaned)
}

pub(super) fn clean_round_text(
    mut value: String,
    field: String,
    sanitizer: &mut TextSanitizer,
) -> Result<String, GoalError> {
    if value.contains('\0') {
        return Err(invalid(
            field,
            message!(messages, "core-validation-failed-nul-byte"),
        ));
    }
    sanitizer.clean(&mut value, &field);
    if value.trim().is_empty() {
        return Err(invalid(
            field,
            message!(messages, "core-validation-failed-empty"),
        ));
    }
    Ok(value)
}

pub(super) fn clean_optional_round_text(
    value: Option<String>,
    field: String,
    sanitizer: &mut TextSanitizer,
) -> Result<Option<String>, GoalError> {
    value
        .map(|text| clean_round_text(text, field, sanitizer))
        .transpose()
}

fn char_len(text: Option<&str>) -> usize {
    text.map_or(0, |value| value.chars().count())
}

pub(in crate::domain) async fn lookup_used_tasks(
    tx: &DatabaseTransaction,
    space_id: Uuid,
    used: &[NewRoundUsed],
) -> Result<Vec<Option<space_task::Model>>, sea_orm::DbErr> {
    let references: Vec<_> = used.iter().map(|item| item.task.clone()).collect();
    tasks_by_reference(tx, &space_id.to_string(), &references).await
}

async fn resolve_round_used(
    tx: &DatabaseTransaction,
    row: &space_goal::Model,
    used: &[NewRoundUsed],
) -> Result<UsedResults, GoalError> {
    if used.is_empty() {
        return Ok(UsedResults::default());
    }
    let found = lookup_used_tasks(tx, row.space_id, used).await?;
    let ids: Vec<_> = found
        .iter()
        .flatten()
        .filter(|task| task.goal_id == Some(row.id))
        .map(|task| task.id)
        .collect();
    let locked = TaskRepository::builder()
        .connection(tx)
        .build()
        .lock_no_key_update(&ids)
        .await?;
    validate_used_results(tx, row, (used, &found), &locked, None).await
}

pub(in crate::domain) async fn validate_used_results(
    tx: &DatabaseTransaction,
    row: &space_goal::Model,
    (used, found): (&[NewRoundUsed], &[Option<space_task::Model>]),
    locked: &[space_task::Model],
    planner: Option<Uuid>,
) -> Result<UsedResults, GoalError> {
    let tasks = named_used_tasks(row, used, found)?;
    let ids: Vec<_> = locked.iter().map(|task| task.id).collect();
    let locked: HashMap<_, _> = locked.iter().map(|task| (task.id, task)).collect();
    let plans = GoalPlanItemRepository::builder().connection(tx).build();
    let held = plans.tasks_held_in_goal(row.id, &ids).await?;
    let adopted = checkpoint_plan_agents(&plans, row.id, locked.values().copied(), planner).await?;
    let results: HashMap<_, _> = TaskResultRepository::builder()
        .connection(tx)
        .build()
        .for_tasks(&ids)
        .await?
        .into_iter()
        .map(|result| ((result.task_id, result.version), result.id))
        .collect();
    let mut chosen = UsedResults {
        count: used.len(),
        ..UsedResults::default()
    };
    let mut seen = HashSet::new();
    let mut seen_tasks = HashSet::new();
    let goal = (row.id, goal_key(row));
    for (idx, (item, observed)) in used.iter().zip(tasks).enumerate() {
        let task = match locked.get(&observed.id) {
            Some(task) => *task,
            None if observed.goal_id != Some(row.id) => observed,
            None => return Err(GoalError::NotFound),
        };
        let in_plan = task.planner_person_id.is_some() || held.contains(&task.id);
        let planned_by = task
            .planner_agent_id
            .or_else(|| adopted.get(&task.id).copied());
        let result_id = check_used_item(
            (goal.0, &goal.1),
            (idx, item),
            (
                task,
                in_plan,
                planner.is_none_or(|agent| planned_by == Some(agent)),
            ),
            &results,
        )?;
        if seen.insert(result_id) {
            chosen.result_ids.push(result_id);
        }
        if seen_tasks.insert(task.random_id) {
            chosen.task_ids.push(task.random_id);
        }
    }
    Ok(chosen)
}

async fn checkpoint_plan_agents<'a>(
    plans: &GoalPlanItemRepository<'_, DatabaseTransaction>,
    goal: Uuid,
    tasks: impl Iterator<Item = &'a space_task::Model>,
    planner: Option<Uuid>,
) -> Result<HashMap<Uuid, Uuid>, GoalError> {
    if planner.is_none() {
        return Ok(HashMap::new());
    }
    let adopted: Vec<_> = tasks
        .filter(|task| task.planner_agent_id.is_none())
        .map(|task| task.id)
        .collect();
    Ok(plans.earliest_plan_agents(goal, &adopted).await?)
}

fn check_used_item(
    (goal_id, goal): (Uuid, &str),
    (idx, item): (usize, &NewRoundUsed),
    (task, in_plan, caller_planned): (&space_task::Model, bool, bool),
    results: &HashMap<(Uuid, i64), Uuid>,
) -> Result<Uuid, GoalError> {
    let task_key = format_key(KeyKind::Task, task.number);
    if task.goal_id != Some(goal_id) || !in_plan {
        return Err(invalid(
            format!("used.{idx}.task"),
            message!(
                messages,
                "core-validation-failed-goal-not-planned-task",
                task = MessageValue::Text(task_key),
                goal = MessageValue::Text(goal.to_owned()),
            ),
        ));
    }
    if !caller_planned {
        return Err(invalid(
            format!("used.{idx}.task"),
            message!(
                messages,
                "core-validation-failed-checkpoint-use-own-planned-task"
            ),
        ));
    }
    let no_result = || {
        invalid(
            format!("used.{idx}.version"),
            message!(
                messages,
                "core-validation-failed-goal-no-task-result",
                task = MessageValue::Text(task_key.clone()),
                version = MessageValue::Count(item.version),
            ),
        )
    };
    if item.version < 1 {
        return Err(no_result());
    }
    results
        .get(&(task.id, item.version))
        .copied()
        .ok_or_else(no_result)
}

fn named_used_tasks<'a>(
    row: &space_goal::Model,
    used: &[NewRoundUsed],
    found: &'a [Option<space_task::Model>],
) -> Result<Vec<&'a space_task::Model>, GoalError> {
    let goal = goal_key(row);
    used.iter()
        .zip(found)
        .enumerate()
        .map(|(idx, (item, task))| {
            task.as_ref().ok_or_else(|| {
                let detail = if item.task.trim().is_empty() {
                    message!(
                        messages,
                        "core-validation-failed-goal-planned-task-required",
                        goal = MessageValue::Text(goal.clone()),
                    )
                } else {
                    message!(
                        messages,
                        "core-validation-failed-goal-not-planned-task",
                        task = MessageValue::Text(item.task.clone()),
                        goal = MessageValue::Text(goal.clone()),
                    )
                };
                invalid(format!("used.{idx}.task"), detail)
            })
        })
        .collect()
}

async fn insert_round(
    write: &Write<'_>,
    caller: &Caller,
    (row, pursuit, number): (&space_goal::Model, &space_goal_pursuit::Model, i64),
    cleaned: CleanedRound,
    now: DateTime<Utc>,
) -> Result<space_goal_round::Model, GoalError> {
    let tx = write.transaction();
    let round = GoalRoundRepository::builder()
        .connection(tx)
        .build()
        .insert(space_goal_round::ActiveModel {
            id: Set(primary_key()),
            tenant_id: Set(row.tenant_id),
            goal_id: Set(row.id),
            number: Set(number),
            pursuit_id: Set(pursuit.id),
            agent_id: Set(pursuit.agent_id),
            person_id: Set(require_stored_id(caller.person_id())?),
            headline: Set(cleaned.headline),
            plan_read_back: Set(cleaned.plan_read_back),
            created_at: Set(now.fixed_offset()),
        })
        .await?;
    let found: Vec<_> = cleaned
        .found
        .into_iter()
        .enumerate()
        .map(|(position, item)| space_goal_round_found::ActiveModel {
            round_id: Set(round.id),
            position: Set(position as i32),
            tenant_id: Set(row.tenant_id),
            words: Set(item.words),
            evidence_link: Set(item.evidence_link),
        })
        .collect();
    GoalRoundFoundRepository::builder()
        .connection(tx)
        .build()
        .insert_many(found)
        .await?;
    Ok(round)
}

async fn record_findings(
    write: &mut Write<'_>,
    (caller, space): (&Caller, &AuthorizedSpace),
    (row, pursuit): (&space_goal::Model, &space_goal_pursuit::Model),
    round_id: Uuid,
    items: Vec<NewRoundFinding>,
) -> Result<(Vec<space_goal_finding::Model>, super::confirmation::Synced), GoalError> {
    if items.is_empty() {
        return Ok((Vec::new(), super::confirmation::Synced::default()));
    }
    let draft = draft(write.transaction(), row).await?;
    let identities = GoalCheckRepository::builder()
        .connection(write.transaction())
        .build()
        .for_goal(row.id)
        .await?;
    let mut prepared = Vec::with_capacity(items.len());
    for (idx, item) in items.into_iter().enumerate() {
        let (number, check) = check_by_reference(row, &draft, &identities, &item.check, "check")
            .map_err(|err| round_finding_error(idx, err))?;
        prepared.push(FindingInput {
            evidence_agent_id: None,
            evidence_token: None,
            evidence_version_id: evidence_version(
                write,
                caller,
                space,
                item.finding.evidence.as_deref(),
            )
            .await?,
            evidence_file_id: None,
            has_file: false,
            number,
            check,
            input: item.finding,
            round_id: Some(round_id),
        });
    }
    record_goal_findings(
        write,
        (caller, space),
        (row, Some(pursuit), WriteOperation::AddRound),
        prepared,
    )
    .await
    .map_err(|(idx, err)| match idx {
        Some(idx) => round_finding_error(idx, err),
        None => err,
    })
}

fn round_finding_error(index: usize, error: GoalError) -> GoalError {
    match error {
        GoalError::Validation { field, detail } => GoalError::Validation {
            field: format!("findings.{index}.{field}"),
            detail,
        },
        other => GoalError::RoundFinding {
            index,
            source: Box::new(other),
        },
    }
}

pub(in crate::domain) async fn mark_used_results(
    write: &Write<'_>,
    agent_id: Uuid,
    result_ids: &[Uuid],
    now: DateTime<Utc>,
) -> Result<(), GoalError> {
    if result_ids.is_empty() {
        return Ok(());
    }
    TaskResultRepository::builder()
        .connection(write.transaction())
        .build()
        .mark_used(result_ids, agent_id, now.fixed_offset())
        .await?;
    Ok(())
}

fn record_round_event(
    write: &mut Write<'_>,
    caller: &Caller,
    row: &space_goal::Model,
    round: &space_goal_round::Model,
    (findings, used): (&[space_goal_finding::Model], &UsedResults),
) {
    let metadata = BTreeMap::from([
        ("round_id".into(), json!(round.id)),
        ("number".into(), json!(round.number)),
        ("headline".into(), json!(round.headline)),
        ("findings".into(), json!(findings.len())),
        ("used".into(), json!(used.count)),
        ("goal_id".into(), json!(row.id)),
        ("used_result_ids".into(), json!(used.result_ids)),
    ]);
    write.record_metadata(
        WriteOperation::AddRound,
        &caller.tenant_id,
        vec![object_refs("goal", row.id, Some(row.space_id))],
        metadata,
    );
}

async fn insert_decisions(
    write: &Write<'_>,
    row: &space_goal::Model,
    round: Uuid,
    decisions: Vec<DecisionInput>,
) -> Result<(), GoalError> {
    if decisions.is_empty() {
        return Ok(());
    }
    let tx = write.transaction();
    let first = SpaceRepository::builder()
        .connection(tx)
        .build()
        .take_numbers(
            &row.space_id.to_string(),
            space::Column::NextDecisionNumber,
            decisions.len() as i64,
        )
        .await?;
    let decisions: Vec<_> = decisions
        .into_iter()
        .enumerate()
        .map(|(position, item)| space_goal_round_decision::ActiveModel {
            round_id: Set(round),
            position: Set(position as i32),
            tenant_id: Set(row.tenant_id),
            space_id: Set(row.space_id),
            number: Set(first + position as i64),
            choice: Set(item.choice),
            reason: Set(item.reason),
            alternatives_ruled_out: Set(item.alternatives_ruled_out),
            dead_ends: Set(item.dead_ends),
        })
        .collect();
    GoalRoundDecisionRepository::builder()
        .connection(tx)
        .build()
        .insert_many(decisions)
        .await?;
    Ok(())
}
