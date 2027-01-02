use crate::domain::space_access::AuthorizedSpace;
use crate::repository::unique_uuids;
use std::collections::{BTreeMap, BTreeSet};
use std::iter::once;
use std::slice::from_ref;

use chrono::{DateTime, Utc};
use lorebay_messages::{Message, Value as MessageValue, message};
use sea_orm::{DatabaseTransaction, DbErr, Set};
use serde_json::json;
use uuid::Uuid;

use super::change::{
    draft, goal_key, lock_owned_goal, next_version, require_revision as require_goal_revision,
    require_state,
};
use super::change_proposal::{TaskScope, lock_tasks_and_requests};
use super::confirmation::{self, Touched};
use super::gates::GateScope;
use super::health;
use super::input::clean_line;
use super::pursuit::{
    end_pursuits, latest_row, pursuer_name, queue_goal_agent_notices, queue_pursuer_notice,
};
use super::read::render;
use super::reopened_gates;
use super::words::{
    goal_achieved_reason, goal_dropped_reason, goal_returned_reason, queue_goal_task_notices,
};
use super::{DropEffects, GoalDrop, GoalError, GoalWrite};
use crate::StoredReason;
use crate::domain::confirmation::{
    Confirmation, ConfirmationFacts, ConfirmationOperation, ConfirmationTarget, DropGoalFacts,
};
use crate::domain::key::{KeyKind, format_key};
use crate::domain::people::people_names;
use crate::domain::space_access::SpaceAccessError;
use crate::domain::stored::require_stored_id;
use crate::domain::task_leases::{
    cascade_walk, finish_canceled_task, has_unlocked_open_children, open_descendant_ids, task_event,
};
use crate::domain::task_state::{TaskState, change_state, record_goal_states};
use crate::entity::{space_goal, space_goal_pursuit, space_task};
use crate::operation::object_refs;
use crate::repository::{GoalRepository, PersonRequestRepository, TaskRepository};
use crate::{Caller, RemovalConfirmation, TASK_CANCELED, Write, WriteOperation, messages};

/// Whether ending preview lines join into one sentence or stand on their own.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum PreviewCase {
    ConfirmationCard,
    Joined,
    Separate,
}

#[derive(Clone, Debug)]
pub(super) struct LockedGoal {
    pub(super) goal: space_goal::Model,
    pub(super) goals: BTreeSet<Uuid>,
    pub(super) open_tasks: Vec<space_task::Model>,
}

impl LockedGoal {
    pub(super) fn goal_ids(&self) -> Vec<Uuid> {
        self.goals.iter().copied().collect()
    }
}

/// How an active goal ends.
#[derive(Clone, Debug)]
pub(super) enum Ending {
    Achieved,
    /// Dropped for its owner's one-line reason.
    Dropped(String),
    ReturnedToProposed,
}

impl Ending {
    pub(super) const fn state(&self) -> &'static str {
        match self {
            Self::Achieved => "achieved",
            Self::Dropped(_) => "dropped",
            Self::ReturnedToProposed => "proposed",
        }
    }

    /// The kind of notice the pursuing agent reads.
    const fn notice(&self) -> &'static str {
        match self {
            Self::Achieved => "goal_achieved",
            Self::Dropped(_) => "goal_dropped",
            Self::ReturnedToProposed => "goal_returned",
        }
    }

    fn drop_reason(&self) -> Option<String> {
        match self {
            Self::Achieved | Self::ReturnedToProposed => None,
            Self::Dropped(reason) => Some(reason.clone()),
        }
    }
}

/// Drops an active goal only after confirming its preview and one-line reason.
pub async fn drop_goal(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    goal: &str,
    mut input: GoalDrop,
) -> Result<GoalWrite, GoalError> {
    let (authorized, locked) =
        lock_owned_goal(write, caller, space, goal, WriteOperation::DropGoal).await?;
    let row = &locked.goal;
    require_state(write, row).await?;
    require_goal_revision(row, input.revision)?;
    match input.confirm {
        RemovalConfirmation::Preview => {
            lock_tasks_and_requests(write, &locked, TaskScope::None, None).await?;
            let (preview, effects, confirmation, _) =
                drop_preview_and_token(write, caller, row, &locked.open_tasks).await?;
            Err(GoalError::DropPreview {
                goal: goal_key(row),
                preview,
                effects: Box::new(effects),
                confirmation,
            })
        }
        RemovalConfirmation::Confirmed(token) => {
            clean_drop_reason(write, &mut input.reason)?;
            let (preview, effects, confirmation, expected) =
                drop_preview_and_token(write, caller, row, &locked.open_tasks).await?;
            if !Confirmation::verify(&token, &expected) {
                return Err(GoalError::DropPreviewChanged {
                    goal: goal_key(row),
                    preview,
                    effects: Box::new(effects),
                    confirmation,
                });
            }
            let row = locked.goal;
            let open = locked.open_tasks;
            finish_drop_goal(write, caller, &authorized, &row, (input.reason, open)).await
        }
        RemovalConfirmation::Approved => {
            clean_drop_reason(write, &mut input.reason)?;
            let row = locked.goal;
            let open = locked.open_tasks;
            finish_drop_goal(write, caller, &authorized, &row, (input.reason, open)).await
        }
    }
}

fn clean_drop_reason(write: &Write<'_>, reason: &mut String) -> Result<(), GoalError> {
    clean_line(
        reason,
        "reason",
        write.state().settings().core.texts.reason,
        message!(messages, "core-validation-failed-goal-reason-line"),
    )?;
    Ok(())
}

async fn finish_drop_goal(
    write: &mut Write<'_>,
    caller: &Caller,
    authorized: &AuthorizedSpace,
    row: &space_goal::Model,
    (reason, open): (String, Vec<space_task::Model>),
) -> Result<GoalWrite, GoalError> {
    let ending = Ending::Dropped(reason);
    let updated = end_goal(write, caller, row, (ending, open)).await?;
    let actor = (caller, authorized);
    confirmation::sync(write, actor, &updated, Touched::Nothing).await?;
    render(
        (write.transaction(), write.state(), caller),
        updated,
        authorized,
        None,
    )
    .await
}

async fn drop_preview_and_token(
    write: &Write<'_>,
    caller: &Caller,
    row: &space_goal::Model,
    open: &[space_task::Model],
) -> Result<(Vec<Message>, DropEffects, String, Confirmation), GoalError> {
    let pursuer = pursuer_name(write, caller, row.id).await?;
    let (preview, effects) = drop_preview_lines(write, row, pursuer.as_ref(), open).await?;
    let expected = drop_goal_confirmation(row, pursuer.as_ref(), open, effects.withdrawn_requests)?;
    let confirmation = expected.encode()?;
    Ok((preview, effects, confirmation, expected))
}

fn drop_goal_confirmation(
    row: &space_goal::Model,
    pursuer: Option<&(String, space_goal_pursuit::Model)>,
    open: &[space_task::Model],
    withdrawn_requests: usize,
) -> anyhow::Result<Confirmation> {
    let mut planned_canceled = 0_u64;
    let mut told_tasks = BTreeSet::new();
    for task in open {
        if task.state == "planned" {
            planned_canceled += 1;
        } else {
            told_tasks.insert(task.id);
        }
    }
    let released_agents = pursuer
        .iter()
        .map(|(_, pursuit)| pursuit.agent_id)
        .collect::<BTreeSet<_>>();
    Ok(Confirmation {
        operation: ConfirmationOperation::DropGoal,
        target: ConfirmationTarget::Goal(row.id),
        facts: ConfirmationFacts::DropGoal(DropGoalFacts {
            planned_canceled,
            withdrawn_requests: u64::try_from(withdrawn_requests)?,
            released_agents,
            told_tasks,
        }),
    })
}

async fn drop_preview_lines(
    write: &Write<'_>,
    goal: &space_goal::Model,
    pursuer: Option<&(String, space_goal_pursuit::Model)>,
    open: &[space_task::Model],
) -> Result<(Vec<Message>, DropEffects), GoalError> {
    let mut preview = ending_preview_lines(goal, pursuer, open, PreviewCase::Separate);
    let request_count = count_drop_requests(write, goal.id, open).await?;
    if request_count > 0 {
        preview.push(message!(
            messages,
            "goal-drop-preview-withdraw-requests",
            count = MessageValue::Count(i64::try_from(request_count).unwrap_or(i64::MAX)),
        ));
    }
    let canceled_tasks = open.iter().filter(|task| task.state == "planned").count();
    let told_tasks = open.len().saturating_sub(canceled_tasks);
    let effects = DropEffects {
        canceled_tasks,
        told_tasks,
        withdrawn_requests: request_count,
        released_agent: pursuer.map(|(name, _)| name.clone()),
    };
    Ok((preview, effects))
}

async fn count_drop_requests(
    write: &Write<'_>,
    goal_id: Uuid,
    open: &[space_task::Model],
) -> Result<usize, GoalError> {
    let now = health::now(write)?;
    let tx = write.transaction();
    let repo = PersonRequestRepository::builder().connection(tx).build();
    let goal_gates = reopened_gates(tx, GateScope::Goals(&[goal_id]), now).await?;
    let mut ids: BTreeSet<Uuid> = repo
        .open_on_goal(goal_id, now, &goal_gates)
        .await?
        .into_iter()
        .filter(|row| {
            matches!(
                row.kind.as_str(),
                "blocked_goal" | "ownership" | "goal_change" | "achievement"
            )
        })
        .map(|row| row.id)
        .collect();
    let planned_ids: Vec<Uuid> = open
        .iter()
        .filter(|task| task.state == "planned")
        .map(|task| task.id)
        .collect();
    if !planned_ids.is_empty() {
        let task_gates = reopened_gates(tx, GateScope::Tasks(&planned_ids), now).await?;
        ids.extend(
            repo.effective_open_for_tasks(&planned_ids, now, &task_gates)
                .await?
                .into_iter()
                .map(|row| row.id),
        );
    }
    Ok(ids.len())
}

/// What ending a goal does to its pursuit and open tasks, a line each.
pub(super) fn ending_preview_lines(
    goal: &space_goal::Model,
    pursuer: Option<&(String, space_goal_pursuit::Model)>,
    open: &[space_task::Model],
    case: PreviewCase,
) -> Vec<Message> {
    let mut planned = 0_usize;
    let mut held = Vec::new();
    for task in open {
        if task.state == "planned" {
            planned += 1;
        } else {
            held.push(task);
        }
    }
    if case == PreviewCase::ConfirmationCard {
        return confirmation_lines(pursuer.map(|(name, _)| name.as_str()), planned, held.len());
    }
    let place = |first: bool| {
        let kind = if first || case == PreviewCase::Separate {
            "first"
        } else {
            "next"
        };
        MessageValue::Text(kind.to_owned())
    };
    let mut preview = Vec::new();
    if let Some((agent, _)) = pursuer {
        preview.push(message!(
            messages,
            "goal-drop-preview-release",
            agent = MessageValue::Text(agent.clone()),
            goal = MessageValue::Text(goal_key(goal)),
        ));
    }
    if planned > 0 {
        preview.push(message!(
            messages,
            "goal-drop-preview-cancel",
            place = place(preview.is_empty()),
            count = MessageValue::Count(i64::try_from(planned).unwrap_or(i64::MAX)),
        ));
    }
    if held.len() == 1 {
        preview.push(message!(
            messages,
            "goal-drop-preview-tell-one",
            place = place(preview.is_empty()),
            task = MessageValue::Text(format_key(KeyKind::Task, held[0].number)),
        ));
    } else if held.len() > 1 {
        preview.push(message!(
            messages,
            "goal-drop-preview-tell-many",
            place = place(preview.is_empty()),
            count = MessageValue::Count(i64::try_from(held.len()).unwrap_or(i64::MAX)),
        ));
    }
    preview
}

fn confirmation_lines(pursuer: Option<&str>, planned: usize, working: usize) -> Vec<Message> {
    let mut lines = Vec::new();
    if planned > 0 {
        lines.push(message!(
            messages,
            "goal-confirm-card-cancel",
            count = MessageValue::Count(i64::try_from(planned).unwrap_or(i64::MAX)),
        ));
    }
    if let Some(agent) = pursuer {
        lines.push(message!(
            messages,
            "goal-confirm-card-release",
            agent = MessageValue::Text(agent.to_owned()),
        ));
    }
    if working > 0 {
        lines.push(message!(
            messages,
            "goal-confirm-card-tell",
            count = MessageValue::Count(i64::try_from(working).unwrap_or(i64::MAX)),
        ));
    }
    lines
}

/// Finishes an active goal: its pursuit and planned tasks end, and its agents are told.
pub(super) async fn end_goal(
    write: &mut Write<'_>,
    caller: &Caller,
    row: &space_goal::Model,
    (ending, open): (Ending, Vec<space_task::Model>),
) -> Result<space_goal::Model, GoalError> {
    let pursuer = pursuer_name(write, caller, row.id).await?;
    let clock_now = health::now(write)?;
    if row.kind == "standing" {
        let rest = super::requests::rest_until(write.transaction(), &[row.id], clock_now)
            .await?
            .remove(&row.id);
        while super::periods::advance(write, row, clock_now, rest).await? {
            super::updates::capture_elapsed_period(write, row, clock_now).await?;
        }
    }
    let now = super::periods::close_time(write, row, clock_now).await?;
    let updated = update_ended_goal(write, caller, row, &ending, now).await?;
    super::requests::close_for_ended_goal(write, caller, &updated).await?;
    if !matches!(ending, Ending::ReturnedToProposed) {
        let metadata = match ending {
            Ending::Dropped(_) => [("recipients".into(), json!([row.owner_person_id]))].into(),
            Ending::Achieved | Ending::ReturnedToProposed => BTreeMap::new(),
        };
        write.record_kind_metadata(
            write.current_operation().ok_or(GoalError::NotFound)?,
            match ending {
                Ending::Dropped(_) => crate::GOAL_DROPPED,
                _ => crate::GOAL_ACHIEVED,
            },
            &caller.tenant_id,
            (
                vec![object_refs("goal", row.id, Some(row.space_id))],
                metadata,
            ),
        );
    }
    super::change_proposal::stale_changes(write, caller, &updated, None).await?;
    let reason = ending_reason(write, caller, row, &ending).await?;
    if let Some((_, pursuit)) = &pursuer {
        let groups = BTreeMap::from([(&reason, vec![pursuit])]);
        end_pursuits(write, &caller.tenant_id, &groups, now).await?;
        queue_pursuer_notice(write, caller, ending.notice(), (pursuit, None), now)?;
    }
    let cancel = (open, reason);
    cancel_and_notify_open_tasks(write, caller, &updated, cancel, now.timestamp_millis()).await?;
    super::outline::capture_finished_counts(write, &updated, now).await?;
    Ok(updated)
}

async fn update_ended_goal(
    write: &mut Write<'_>,
    caller: &Caller,
    row: &space_goal::Model,
    ending: &Ending,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<space_goal::Model, GoalError> {
    let period_due = super::periods::end(
        write,
        row,
        (ending, require_stored_id(caller.person_id())?),
        now,
    )
    .await?;
    let mut active = confirmation::ConfirmationColumns::default().apply(row).1;
    active.state = Set(ending.state().into());
    active.finished_at =
        Set((!matches!(ending, Ending::ReturnedToProposed)).then_some(now.fixed_offset()));
    active.finished_by_person_id = Set((!matches!(ending, Ending::ReturnedToProposed))
        .then_some(require_stored_id(caller.person_id())?));
    active.drop_reason = Set(ending.drop_reason());
    active.revision = Set(row.revision + 1);
    active.updated_at = Set(now.fixed_offset());
    health::apply(
        write,
        row,
        &mut active,
        health::Derived {
            ready: false,
            fallback: None,
            rules: Vec::new(),
            due_at: period_due,
        },
    )?;
    Ok(GoalRepository::builder()
        .connection(write.transaction())
        .build()
        .update(active)
        .await?)
}

/// Why the end cancels the goal's planned tasks and ends its pursuit.
async fn ending_reason(
    write: &Write<'_>,
    caller: &Caller,
    goal: &space_goal::Model,
    ending: &Ending,
) -> Result<StoredReason, GoalError> {
    if matches!(ending, Ending::ReturnedToProposed) {
        return Ok(goal_returned_reason(&goal_key(goal)));
    }
    if matches!(ending, Ending::Achieved) {
        return Ok(goal_achieved_reason(&goal_key(goal)));
    }
    let names = people_names(
        write.transaction(),
        &caller.tenant_id,
        &[caller.person_id().to_owned()],
    )
    .await?;
    let dropper = names.get(caller.person_id()).map(String::as_str);
    Ok(goal_dropped_reason(
        &goal_key(goal),
        dropper,
        write.state().settings().core.texts.reason,
    ))
}

fn affected_open_tasks(
    goal_id: Uuid,
    tasks: Vec<space_task::Model>,
    (planned_desc, held_desc): (&BTreeSet<Uuid>, &BTreeSet<Uuid>),
) -> Vec<space_task::Model> {
    tasks
        .into_iter()
        .filter(|task| {
            task.goal_id == Some(goal_id)
                || planned_desc.contains(&task.id)
                || held_desc.contains(&task.id)
        })
        .collect()
}

/// Computes the deduplicated open tasks a goal ending cancels or notifies, matching execution.
pub(super) async fn preview_open_with_descendants(
    tx: &DatabaseTransaction,
    goal_id: Uuid,
) -> Result<Vec<space_task::Model>, DbErr> {
    let repo = TaskRepository::builder().connection(tx).build();
    let direct = repo.open_under_goal(goal_id).await?;
    let planned_roots: Vec<_> = direct
        .iter()
        .filter(|task| task.state == "planned")
        .cloned()
        .collect();
    if planned_roots.is_empty() {
        return Ok(direct);
    }
    let root_ids: Vec<_> = planned_roots.iter().map(|task| task.id).collect();
    let desc_ids = open_descendant_ids(tx, &root_ids).await?;
    if desc_ids.is_empty() {
        return Ok(direct);
    }
    let desc_rows = repo.by_ids(&desc_ids).await?;
    let mut out = direct;
    let seen: BTreeSet<Uuid> = out.iter().map(|task| task.id).collect();
    out.extend(desc_rows.into_iter().filter(|row| !seen.contains(&row.id)));
    let (planned_desc, held_desc) = cascade_walk(&planned_roots, &out);
    Ok(affected_open_tasks(
        goal_id,
        out,
        (&planned_desc, &held_desc),
    ))
}

/// Locks open tasks under `goal_id`, open descendants of its Planned tasks, and `also` in ID order.
/// Returns only the affected goal tasks and reachable descendants; `also` adds locks without widening that set.
/// Call only while holding `goal_id`'s `NO KEY UPDATE` lock so filing cannot change the set.
pub(super) async fn lock_open_with_descendants(
    write: &Write<'_>,
    goal_id: Uuid,
    also: &[Uuid],
    locked_goals: &BTreeSet<Uuid>,
) -> Result<Vec<space_task::Model>, GoalError> {
    let tx = write.transaction();
    let repo = TaskRepository::builder().connection(tx).build();
    let direct = repo.open_under_goal(goal_id).await?;
    let planned_ids: Vec<_> = direct
        .iter()
        .filter(|task| task.state == "planned")
        .map(|task| task.id)
        .collect();
    let mut ids: Vec<_> = direct.iter().map(|task| task.id).collect();
    if !planned_ids.is_empty() {
        ids.extend(open_descendant_ids(tx, &planned_ids).await?);
    }
    ids.sort_unstable();
    ids.dedup();
    let scope: BTreeSet<_> = ids.iter().copied().collect();
    ids.extend_from_slice(also);
    let locked = repo.lock_no_key_update(&ids).await?;
    if locked
        .iter()
        .any(|task| task.goal_id.is_some_and(|id| !locked_goals.contains(&id)))
    {
        write.mark_stale_plan();
        return Err(SpaceAccessError::StalePlan.into());
    }
    let open: Vec<_> = locked
        .into_iter()
        .filter(|task| {
            scope.contains(&task.id)
                && matches!(task.state.as_str(), "planned" | "working" | "waiting")
        })
        .collect();
    let locked_ids: BTreeSet<Uuid> = open.iter().map(|task| task.id).collect();
    let direct_planned: Vec<_> = open
        .iter()
        .filter(|task| task.goal_id == Some(goal_id) && task.state == "planned")
        .cloned()
        .collect();
    let (planned_desc, held_desc) = cascade_walk(&direct_planned, &open);
    let parents: Vec<Uuid> = direct_planned
        .iter()
        .map(|task| task.id)
        .chain(planned_desc.iter().copied())
        .collect();
    if has_unlocked_open_children(tx, &parents, &locked_ids).await? {
        write.mark_stale_plan();
        return Err(SpaceAccessError::StalePlan.into());
    }
    Ok(affected_open_tasks(
        goal_id,
        open,
        (&planned_desc, &held_desc),
    ))
}

async fn cancel_and_notify_open_tasks(
    write: &mut Write<'_>,
    caller: &Caller,
    goal: &space_goal::Model,
    (open, reason): (Vec<space_task::Model>, StoredReason),
    now_ms: i64,
) -> Result<(), GoalError> {
    let (mut planned, mut held, mut below) = (Vec::new(), Vec::new(), Vec::new());
    for task in open {
        if task.goal_id != Some(goal.id) {
            below.push(task);
        } else if task.state == "planned" {
            planned.push(task);
        } else {
            held.push(task.clone());
            below.push(task);
        }
    }
    if !planned.is_empty() {
        for task in &mut planned {
            change_state(
                task,
                TaskState::Canceled,
                Some(reason.clone()),
                caller,
                now_ms,
            )
            .map_err(anyhow::Error::from)?;
        }
        cancel_planned_tasks(write, caller, (planned, below), now_ms).await?;
    }
    queue_goal_task_notices(write, caller, goal, &held, None)
}

async fn cancel_planned_tasks(
    write: &mut Write<'_>,
    caller: &Caller,
    (planned, below): (Vec<space_task::Model>, Vec<space_task::Model>),
    now_ms: i64,
) -> Result<(), GoalError> {
    if planned.is_empty() {
        return Ok(());
    }
    save_canceled_tasks(write.transaction(), &planned).await?;
    for task in &planned {
        task_event(
            write,
            &caller.tenant_id,
            task,
            (TASK_CANCELED, "planned"),
            now_ms,
        )?;
    }
    let other_goals = unique_uuids(
        &below
            .iter()
            .filter_map(|t| t.goal_id)
            .filter(|id| Some(*id) != planned[0].goal_id)
            .collect::<Vec<_>>(),
    );
    let ended_at = planned[0].ended_at.unwrap_or(planned[0].state_changed_at);
    finish_canceled_task(
        write,
        &caller.tenant_id,
        Some(caller),
        (&planned, below),
        (now_ms, ended_at),
    )
    .await
    .map_err(GoalError::Internal)?;
    super::pursuit::refresh_goals(write, &other_goals).await?;
    Ok(())
}

/// Saves tasks that `change_state` canceled alike, in one statement.
pub(super) async fn save_canceled_tasks(
    tx: &DatabaseTransaction,
    tasks: &[space_task::Model],
) -> Result<(), DbErr> {
    let Some(sample) = tasks.first() else {
        return Ok(());
    };
    let ids: Vec<_> = tasks.iter().map(|task| task.id).collect();
    let update = space_task::ActiveModel {
        state: Set(sample.state.clone()),
        state_reason: Set(sample.state_reason.clone()),
        state_reason_code: Set(sample.state_reason_code.clone()),
        state_reason_values: Set(sample.state_reason_values.clone()),
        state_changed_by: Set(sample.state_changed_by),
        state_changed_agent_id: Set(sample.state_changed_agent_id),
        state_changed_at: Set(sample.state_changed_at),
        ended_at: Set(sample.ended_at),
        claim_lapses_at: Set(sample.claim_lapses_at),
        claim_lease_started_at: Set(sample.claim_lease_started_at),
        claim_lapsed_at: Set(sample.claim_lapsed_at),
        quiet: Set(sample.quiet),
        holder: Set(sample.holder),
        holding_sign_in_id: Set(sample.holding_sign_in_id),
        holding_session_key: Set(sample.holding_session_key.clone()),
        ..Default::default()
    };
    TaskRepository::builder()
        .connection(tx)
        .build()
        .cancel_tasks(&ids, update)
        .await?;
    record_goal_states(tx, tasks, sample.state_changed_at).await
}

/// Reopens a finished goal at a new terms version with health derived from now.
pub async fn reopen_goal(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    goal: &str,
) -> Result<GoalWrite, GoalError> {
    let (authorized, locked) =
        lock_owned_goal(write, caller, space, goal, WriteOperation::ReopenGoal).await?;
    require_state(write, &locked.goal).await?;
    reopen_locked(write, caller, (&authorized, locked)).await
}

pub(super) async fn reopen_locked(
    write: &mut Write<'_>,
    caller: &Caller,
    (authorized, locked): (&AuthorizedSpace, LockedGoal),
) -> Result<GoalWrite, GoalError> {
    super::change_proposal::lock_tasks_and_requests(
        write,
        &locked,
        super::change_proposal::TaskScope::Open,
        None,
    )
    .await?;
    let row = locked.goal;
    let mut draft = draft(write.transaction(), &row).await?;
    next_version(write, caller, &row, &mut draft).await?;
    let now = health::now(write)?;
    let mut facts = row.clone();
    facts.state = "active".into();
    facts.active_since = now.fixed_offset();
    facts.terms_version = draft.terms.version;
    facts.revision = row.revision + 1;
    let actor = (caller, authorized);
    let synced = confirmation::sync(write, actor, &facts, Touched::Terms(facts.revision)).await?;
    super::periods::open(write, &facts, &draft.terms).await?;
    let (facts, mut active) = synced.columns.unwrap_or_default().apply(&facts);
    let loaded = health::load_facts(write, from_ref(&facts)).await?;
    let at = (now, write.task_settings().stalled_after);
    let derived = loaded.derive(&facts, None, at)?;
    active.state = Set("active".into());
    active.active_since = Set(now.fixed_offset());
    active.terms_version = Set(draft.terms.version);
    active.finished_at = Set(None);
    active.finished_by_person_id = Set(None);
    active.drop_reason = Set(None);
    active.revision = Set(row.revision + 1);
    active.updated_at = Set(now.fixed_offset());
    health::apply(write, &row, &mut active, derived)?;
    let updated = GoalRepository::builder()
        .connection(write.transaction())
        .build()
        .update(active)
        .await?;
    super::change_proposal::stale_changes(write, caller, &updated, None).await?;
    notify_reopened(write, caller, &updated, now).await?;
    render(
        (write.transaction(), write.state(), caller),
        updated,
        authorized,
        None,
    )
    .await
}

async fn notify_reopened(
    write: &mut Write<'_>,
    caller: &Caller,
    updated: &space_goal::Model,
    now: DateTime<Utc>,
) -> Result<(), GoalError> {
    write.record_kind_metadata(
        write.current_operation().ok_or(GoalError::NotFound)?,
        crate::GOAL_REOPENED,
        &caller.tenant_id,
        (
            vec![object_refs("goal", updated.id, Some(updated.space_id))],
            [
                ("version".into(), json!(updated.terms_version)),
                ("recipients".into(), json!([updated.owner_person_id])),
            ]
            .into(),
        ),
    );
    let latest = latest_row(write, updated.id).await?;
    if let Some(pursuit) = latest.as_ref() {
        let version = Some(updated.terms_version);
        queue_pursuer_notice(write, caller, "goal_reopened", (pursuit, version), now)?;
    }
    queue_goal_agent_notices(
        write,
        caller,
        updated,
        (
            "goal_reopened",
            latest.as_ref().map(|pursuit| pursuit.agent_id),
        ),
        (Some(updated.terms_version), now),
    )
    .await
}

pub(super) async fn lock_ending_goal(
    write: &Write<'_>,
    space: Uuid,
    reference: &str,
) -> Result<LockedGoal, GoalError> {
    lock_goal_scope(write, space, reference, true).await
}

pub(super) async fn lock_goal_with_gate_tasks(
    write: &Write<'_>,
    space: Uuid,
    reference: &str,
) -> Result<LockedGoal, GoalError> {
    lock_goal_scope(write, space, reference, false).await
}

async fn descendant_tasks(
    tx: &DatabaseTransaction,
    goal_id: Uuid,
) -> Result<Vec<space_task::Model>, GoalError> {
    let direct = TaskRepository::builder()
        .connection(tx)
        .build()
        .open_under_goal(goal_id)
        .await?;
    let roots: Vec<_> = direct
        .iter()
        .filter(|t| t.state == "planned")
        .map(|t| t.id)
        .collect();
    let descendants = open_descendant_ids(tx, &roots).await?;
    Ok(TaskRepository::builder()
        .connection(tx)
        .build()
        .by_ids(&descendants)
        .await?)
}

async fn lock_goal_scope(
    write: &Write<'_>,
    space: Uuid,
    reference: &str,
    with_descendants: bool,
) -> Result<LockedGoal, GoalError> {
    let tx = write.transaction();
    let repo = GoalRepository::builder().connection(tx).build();
    let observed = repo
        .by_space_and_number(space, reference)
        .await?
        .ok_or(GoalError::NotFound)?;
    let extra = if with_descendants {
        descendant_tasks(tx, observed.id).await?
    } else {
        Vec::new()
    };
    let gates = PersonRequestRepository::builder()
        .connection(tx)
        .build()
        .gate_approvals_to_stale(observed.id)
        .await?;
    let also_before: BTreeSet<Uuid> = gates.iter().filter_map(|row| row.from_task_id).collect();
    let gate_tasks = TaskRepository::builder()
        .connection(tx)
        .build()
        .by_ids(&also_before.iter().copied().collect::<Vec<_>>())
        .await?;
    let ids = unique_uuids(
        &once(observed.id)
            .chain(extra.iter().filter_map(|t| t.goal_id))
            .chain(gate_tasks.iter().filter_map(|t| t.goal_id))
            .collect::<Vec<_>>(),
    );
    let goals = repo.lock_by_ids(&ids).await?;
    let goal = goals
        .into_iter()
        .find(|g| g.id == observed.id)
        .ok_or(GoalError::NotFound)?;
    let locked_goals: BTreeSet<Uuid> = ids.into_iter().collect();
    // Re-read pending gate approvals under `goal.id` lock so no new gate ask misses its goal lock; lock source tasks with open tasks in one ID-ordered pass.
    let gates = PersonRequestRepository::builder()
        .connection(tx)
        .build()
        .gate_approvals_to_stale(goal.id)
        .await?;
    let also: Vec<_> = gates.iter().filter_map(|row| row.from_task_id).collect();
    if also.iter().any(|id| !also_before.contains(id)) {
        write.mark_stale_plan();
        return Err(SpaceAccessError::StalePlan.into());
    }
    let open_tasks = if with_descendants {
        lock_open_with_descendants(write, goal.id, &also, &locked_goals).await?
    } else {
        Vec::new()
    };
    Ok(LockedGoal {
        goal,
        goals: locked_goals,
        open_tasks,
    })
}
