use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{DateTime, Utc};
use sea_orm::{ActiveModelTrait, DatabaseTransaction, IntoActiveModel, Set};
use serde_json::json;
use uuid::Uuid;

use super::change::{draft, goal_key, require_state};
use super::findings::readable_goal;
use super::health;
use super::input::invalid;
use super::plan_input::{BlockerRef, CleanedItem, CleanedPlanRevision, clean_plan_input};
use super::pursuit::{Pursuit, PursuitTarget, enter, named_agents, update_goal};
use super::rounds::require_pursuer;
use super::{
    GoalAgent, GoalError, GoalPlan, GoalPlanCheckRef, GoalPlanItem, GoalPlanMilestone,
    GoalPlanTaskRef, NewPlanRevision, PlanRevisionDiff, RecordedPlanRevision,
};
use crate::domain::agent_names::{agent_name, agent_names};
use crate::domain::id::{encode_task_id, primary_key};
use crate::domain::key::{KeyKind, format_key};
use crate::domain::people::people_names;
use crate::domain::request_arrivals::NewArrival;
use crate::domain::space_access::AuthorizedSpace;
use crate::domain::stored::require_stored_id;
use crate::domain::task_leases::{
    TaskFlag, TaskFlagKind, cancel_target, current_flags, finish_canceled_task,
    open_descendant_ids, record_flag_change, task_event,
};
use crate::domain::task_state::{TaskState, change_state};
use crate::domain::tasks::create_goal_planned_task;
use crate::entity::{
    space_goal, space_goal_plan, space_goal_plan_drop, space_goal_plan_item,
    space_goal_plan_item_check, space_goal_plan_milestone, space_goal_plan_milestone_check,
    space_goal_pursuit, space_task, space_task_result,
};
use crate::operation::object_refs;
use crate::repository::{
    GoalCheckRepository, GoalPlanDropRepository, GoalPlanItemCheckRepository,
    GoalPlanItemRepository, GoalPlanMilestoneCheckRepository, GoalPlanMilestoneRepository,
    GoalPlanRepository, GoalRoundRepository, TaskRepository, TaskResultRepository, unique_uuids,
};
use crate::{
    CallTarget, Caller, LibraryState, PersonRef, TASK_CANCELED, TargetKind, Write, WriteOperation,
};

/// Replaces the goal's plan with a new full revision from its current pursuing agent.
pub async fn revise_plan(
    write: &mut Write<'_>,
    caller: &Caller,
    target: PursuitTarget<'_>,
    input: NewPlanRevision,
) -> Result<RecordedPlanRevision, GoalError> {
    let (space, row) = enter(write, caller, target, WriteOperation::RevisePlan).await?;
    require_state(write, &row).await?;
    let pursuit = require_pursuer(write, caller, &row).await?;
    let base_plan = load_checked_base_plan(write.transaction(), &row, input.base).await?;
    let current_rev = input_base(base_plan.as_ref());
    let cleaned = prepare_cleaned_input(write, caller, &row, input).await?;
    let base_items = load_base_items(write.transaction(), base_plan.as_ref()).await?;
    let dropped_ids = dropped_task_ids(&base_items, &cleaned.items);
    let mut locked =
        lock_plan_tasks(write.transaction(), &cleaned.lock_task_ids, &dropped_ids).await?;
    let existing_briefs = resolve_existing_briefs(&cleaned.items, &base_items, &locked.tasks)?;
    let before_flags =
        capture_before_flags(write, &row, &cleaned.items, &dropped_ids, &locked.tasks).await?;
    let now = health::now(write)?;
    let plan = insert_plan_header(
        write,
        caller,
        &row,
        (&cleaned, current_rev + 1, current_rev),
        now,
    )
    .await?;
    let (created_refs, item_rows) = materialize_items(
        write,
        (caller, &space, &row, &pursuit),
        MaterializeSources {
            cleaned: &cleaned,
            base_items: &base_items,
            existing_briefs: &existing_briefs,
            locked_tasks: &locked.tasks,
        },
        plan.id,
    )
    .await?;
    insert_plan_items(write.transaction(), &row, plan.id, &cleaned, &item_rows).await?;
    settle_and_record_revision(
        write,
        caller,
        (&row, &pursuit, &plan, base_plan.as_ref()),
        RevisionEffects {
            cleaned: &cleaned,
            dropped_ids: &dropped_ids,
            locked: &mut locked,
            before_flags: &before_flags,
            created_refs: &created_refs,
        },
        now,
    )
    .await
}

async fn load_checked_base_plan(
    tx: &DatabaseTransaction,
    row: &space_goal::Model,
    given_base: i64,
) -> Result<Option<space_goal_plan::Model>, GoalError> {
    let base_plan = GoalPlanRepository::builder()
        .connection(tx)
        .build()
        .latest_for_goal(row.id)
        .await?;
    let current = input_base(base_plan.as_ref());
    if given_base != current {
        return Err(GoalError::PlanChanged {
            goal: goal_key(row),
            current,
            given: given_base,
        });
    }
    Ok(base_plan)
}

struct RevisionEffects<'a> {
    cleaned: &'a CleanedPlanRevision,
    dropped_ids: &'a [Uuid],
    locked: &'a mut LockedPlanTasks,
    before_flags: &'a HashMap<Uuid, Vec<TaskFlag>>,
    created_refs: &'a [GoalPlanTaskRef],
}

async fn settle_and_record_revision(
    write: &mut Write<'_>,
    caller: &Caller,
    (row, pursuit, plan, base_plan): (
        &space_goal::Model,
        &Pursuit,
        &space_goal_plan::Model,
        Option<&space_goal_plan::Model>,
    ),
    effects: RevisionEffects<'_>,
    now: DateTime<Utc>,
) -> Result<RecordedPlanRevision, GoalError> {
    let RevisionEffects {
        cleaned,
        dropped_ids,
        locked,
        before_flags,
        created_refs,
    } = effects;
    let (canceled_refs, flagged_refs) = settle_dropped_tasks(
        write,
        caller,
        (row, pursuit, plan),
        DropSources {
            dropped_ids,
            descendants: &locked.descendants,
            tasks: &mut locked.tasks,
        },
        (before_flags, now),
    )
    .await?;
    record_restored_flag_changes(
        write,
        (row, &cleaned.items),
        (&locked.tasks, before_flags),
        now,
    )
    .await?;
    update_goal(write, row, Some(&pursuit.row), now).await?;
    record_plan_event(
        write,
        caller,
        row,
        plan,
        (created_refs, &canceled_refs, &flagged_refs),
    );
    build_recorded_plan_revision(write.transaction(), write.state(), row, plan, base_plan).await
}

fn input_base(base: Option<&space_goal_plan::Model>) -> i64 {
    base.map_or(0, |plan| plan.number)
}

/// Reads a recorded plan revision with its diff and task outcomes, for repeated keyed writes.
pub async fn read_plan_revision(
    state: &LibraryState,
    caller: &Caller,
    goal: &str,
    plan_id: Uuid,
) -> Result<RecordedPlanRevision, GoalError> {
    state
        .run_read(
            caller,
            "get_goal",
            CallTarget::Object(TargetKind::Goal, goal),
            async |handle| {
                let tx = handle.transaction();
                let (row, _) = readable_goal(handle, caller, goal).await?;
                let repo = GoalPlanRepository::builder().connection(tx).build();
                let plan = repo
                    .by_id(plan_id)
                    .await?
                    .filter(|plan| plan.goal_id == row.id)
                    .ok_or(GoalError::NotFound)?;
                let base_plan = if plan.base > 0 {
                    repo.at_number(row.id, plan.base).await?
                } else {
                    None
                };
                build_recorded_plan_revision(tx, state, &row, &plan, base_plan.as_ref()).await
            },
        )
        .await
}

/// Loads the goal's current plan and any handover read-back prompt for `pursue_goal`.
pub(in crate::domain) async fn pursuit_plan_and_say(
    tx: &DatabaseTransaction,
    state: &LibraryState,
    goal: &space_goal::Model,
    (current, previous): (&Pursuit, Option<&Pursuit>),
) -> Result<(Option<GoalPlan>, Option<String>), GoalError> {
    let Some(plan) = GoalPlanRepository::builder()
        .connection(tx)
        .build()
        .latest_for_goal(goal.id)
        .await?
    else {
        return Ok((None, None));
    };
    let built = build_goal_plan(tx, state, goal, &plan).await?;
    let say = if let Some(prev) = previous.filter(|prev| prev.agent.id != current.agent.id) {
        let has_round = GoalRoundRepository::builder()
            .connection(tx)
            .build()
            .latest_for_pursuit(current.row.id)
            .await?
            .is_some();
        (!has_round).then(|| {
            format!(
                "You took over {} from {}. Read back its plan in one line in your next round.",
                goal_key(goal),
                prev.agent.name
            )
        })
    } else {
        None
    };
    Ok((Some(built), say))
}

/// Single-task `not_in_plan` flag while a task is Working or Waiting and left out of the plan.
pub(in crate::domain) async fn not_in_plan_flag(
    tx: &DatabaseTransaction,
    space_id: Uuid,
    task_id: Uuid,
    goal_id: Uuid,
) -> Result<Option<TaskFlag>, GoalError> {
    let Some(agent_id) = GoalPlanRepository::builder()
        .connection(tx)
        .build()
        .left_out_agent(goal_id, task_id)
        .await?
    else {
        return Ok(None);
    };
    let names = agent_names(tx, &[space_id]).await?;
    let name = agent_name(&names, agent_id)?;
    Ok(Some(TaskFlag {
        kind: TaskFlagKind::NotInPlan,
        words: format!("left out of {name}'s plan"),
    }))
}

/// Agent name if `task` was left out of its goal's current plan, for lapse cancellation.
pub(in crate::domain) async fn left_out_drop_agent(
    tx: &DatabaseTransaction,
    row: &space_task::Model,
) -> Result<Option<String>, anyhow::Error> {
    let Some(goal_id) = row.goal_id else {
        return Ok(None);
    };
    let Some(agent_id) = GoalPlanRepository::builder()
        .connection(tx)
        .build()
        .left_out_agent(goal_id, row.id)
        .await?
    else {
        return Ok(None);
    };
    let names = agent_names(tx, &[row.space_id]).await?;
    Ok(Some(agent_name(&names, agent_id)?))
}

/// Active pursuit for `task` if its goal's current plan holds it.
pub(in crate::domain) async fn current_plan_pursuer(
    tx: &DatabaseTransaction,
    goal_id: Uuid,
    task_id: Uuid,
) -> Result<Option<space_goal_pursuit::Model>, sea_orm::DbErr> {
    Ok(GoalPlanRepository::builder()
        .connection(tx)
        .build()
        .current_plan_pursuers(&[(goal_id, task_id)])
        .await?
        .remove(&task_id))
}

/// Active pursuits for those `tasks` held by their goal's current plan.
pub(in crate::domain) async fn current_plan_pursuers(
    tx: &DatabaseTransaction,
    tasks: &[space_task::Model],
) -> Result<HashMap<Uuid, space_goal_pursuit::Model>, sea_orm::DbErr> {
    let pairs: Vec<_> = tasks
        .iter()
        .filter_map(|t| Some((t.goal_id?, t.id)))
        .collect();
    GoalPlanRepository::builder()
        .connection(tx)
        .build()
        .current_plan_pursuers(&pairs)
        .await
}

async fn prepare_cleaned_input(
    write: &Write<'_>,
    caller: &Caller,
    row: &space_goal::Model,
    input: NewPlanRevision,
) -> Result<CleanedPlanRevision, GoalError> {
    let tx = write.transaction();
    let draft = draft(write, row).await?;
    let identities = GoalCheckRepository::builder()
        .connection(tx)
        .build()
        .for_goal(row.id)
        .await?;
    let used_milestones = GoalPlanRepository::builder()
        .connection(tx)
        .build()
        .used_milestone_numbers(row.id)
        .await?;
    clean_plan_input(
        tx,
        caller,
        row,
        (&draft, &identities, &used_milestones),
        input,
    )
    .await
}

async fn load_base_items(
    tx: &DatabaseTransaction,
    base_plan: Option<&space_goal_plan::Model>,
) -> Result<HashMap<Uuid, space_goal_plan_item::Model>, GoalError> {
    let Some(plan) = base_plan else {
        return Ok(HashMap::new());
    };
    Ok(GoalPlanItemRepository::builder()
        .connection(tx)
        .build()
        .for_plan(plan.id)
        .await?
        .into_iter()
        .map(|item| (item.task_id, item))
        .collect())
}

fn dropped_task_ids(
    base_items: &HashMap<Uuid, space_goal_plan_item::Model>,
    items: &[CleanedItem],
) -> Vec<Uuid> {
    let kept: HashSet<_> = items.iter().filter_map(|i| i.existing_task_id).collect();
    let mut dropped: Vec<_> = base_items
        .values()
        .filter(|item| !kept.contains(&item.task_id))
        .collect();
    dropped.sort_by_key(|item| item.position);
    dropped.into_iter().map(|item| item.task_id).collect()
}

struct LockedPlanTasks {
    tasks: HashMap<Uuid, space_task::Model>,
    descendants: HashMap<Uuid, Vec<Uuid>>,
}

async fn lock_plan_tasks(
    tx: &DatabaseTransaction,
    input_task_ids: &[Uuid],
    dropped_ids: &[Uuid],
) -> Result<LockedPlanTasks, GoalError> {
    let mut descendants = HashMap::new();
    let mut all_ids = input_task_ids.to_vec();
    all_ids.extend(dropped_ids);
    for &dropped_id in dropped_ids {
        let open_desc = open_descendant_ids(tx, dropped_id).await?;
        all_ids.extend(&open_desc);
        descendants.insert(dropped_id, open_desc);
    }
    let tasks = TaskRepository::builder()
        .connection(tx)
        .build()
        .lock_no_key_update(&all_ids)
        .await?
        .into_iter()
        .map(|task| (task.id, task))
        .collect();
    Ok(LockedPlanTasks { tasks, descendants })
}

fn resolve_existing_briefs(
    items: &[CleanedItem],
    base_items: &HashMap<Uuid, space_goal_plan_item::Model>,
    tasks: &HashMap<Uuid, space_task::Model>,
) -> Result<HashMap<Uuid, Option<String>>, GoalError> {
    let mut briefs = HashMap::new();
    for (idx, item) in items.iter().enumerate() {
        let Some(task_id) = item.existing_task_id else {
            continue;
        };
        let task = tasks.get(&task_id).ok_or(GoalError::NotFound)?;
        let base_brief = base_items.get(&task_id).and_then(|b| b.brief.as_ref());
        let stored = match (&task.brief, base_brief, &item.brief) {
            (Some(_), _, Some(_)) | (_, Some(_), Some(_)) => {
                return Err(invalid(
                    format!("items.{idx}.brief"),
                    "An existing task keeps its brief.",
                ));
            }
            (Some(_), _, None) => None,
            (None, Some(carried), None) => Some(carried.clone()),
            (None, None, Some(given)) => Some(given.clone()),
            (None, None, None) => {
                return Err(invalid(
                    format!("items.{idx}.brief"),
                    "Give a brief for this task.",
                ));
            }
        };
        briefs.insert(task_id, stored);
    }
    Ok(briefs)
}

async fn capture_before_flags(
    write: &Write<'_>,
    goal: &space_goal::Model,
    items: &[CleanedItem],
    dropped_ids: &[Uuid],
    tasks: &HashMap<Uuid, space_task::Model>,
) -> Result<HashMap<Uuid, Vec<TaskFlag>>, GoalError> {
    let now_ms = write.now_millis()?;
    let plan_repo = GoalPlanRepository::builder()
        .connection(write.transaction())
        .build();
    let mut flags = HashMap::new();
    for &id in items
        .iter()
        .filter_map(|i| i.existing_task_id.as_ref())
        .chain(dropped_ids)
    {
        let Some(task) = tasks
            .get(&id)
            .filter(|t| matches!(t.state.as_str(), "working" | "waiting"))
        else {
            continue;
        };
        let mut current = current_flags(write, task, now_ms)
            .await
            .map_err(GoalError::Internal)?;
        if let Some(agent_id) = plan_repo.left_out_agent(goal.id, id).await? {
            let names = agent_names(write.transaction(), &[task.space_id]).await?;
            let name = agent_name(&names, agent_id)?;
            current.push(TaskFlag {
                kind: TaskFlagKind::NotInPlan,
                words: format!("left out of {name}'s plan"),
            });
        }
        flags.insert(id, current);
    }
    Ok(flags)
}

async fn insert_plan_header(
    write: &Write<'_>,
    caller: &Caller,
    row: &space_goal::Model,
    (cleaned, number, base): (&CleanedPlanRevision, i64, i64),
    now: DateTime<Utc>,
) -> Result<space_goal_plan::Model, GoalError> {
    let tx = write.transaction();
    let plan = GoalPlanRepository::builder()
        .connection(tx)
        .build()
        .insert(space_goal_plan::ActiveModel {
            id: Set(primary_key()),
            tenant_id: Set(row.tenant_id),
            space_id: Set(row.space_id),
            goal_id: Set(row.id),
            number: Set(number),
            base: Set(base),
            reason: Set(cleaned.reason.clone()),
            round_cap: Set(cleaned.round_cap),
            agent_id: Set(require_stored_id(caller.agent()?)?),
            person_id: Set(require_stored_id(caller.person_id())?),
            created_at: Set(now.fixed_offset()),
        })
        .await?;
    let milestones: Vec<_> = cleaned
        .milestones
        .iter()
        .enumerate()
        .map(|(position, m)| space_goal_plan_milestone::ActiveModel {
            plan_id: Set(plan.id),
            number: Set(m.number),
            tenant_id: Set(row.tenant_id),
            position: Set(position as i32),
            name: Set(m.name.clone()),
        })
        .collect();
    GoalPlanMilestoneRepository::builder()
        .connection(tx)
        .build()
        .insert_many(milestones)
        .await?;
    let checks: Vec<_> = cleaned
        .milestones
        .iter()
        .flat_map(|m| {
            m.serves.iter().map(
                move |&check_id| space_goal_plan_milestone_check::ActiveModel {
                    plan_id: Set(plan.id),
                    number: Set(m.number),
                    tenant_id: Set(row.tenant_id),
                    check_id: Set(check_id),
                },
            )
        })
        .collect();
    GoalPlanMilestoneCheckRepository::builder()
        .connection(tx)
        .build()
        .insert_many(checks)
        .await?;
    Ok(plan)
}

struct MaterializeSources<'a> {
    cleaned: &'a CleanedPlanRevision,
    base_items: &'a HashMap<Uuid, space_goal_plan_item::Model>,
    existing_briefs: &'a HashMap<Uuid, Option<String>>,
    locked_tasks: &'a HashMap<Uuid, space_task::Model>,
}

async fn materialize_items(
    write: &mut Write<'_>,
    ctx: (&Caller, &AuthorizedSpace, &space_goal::Model, &Pursuit),
    sources: MaterializeSources<'_>,
    plan_id: Uuid,
) -> Result<(Vec<GoalPlanTaskRef>, Vec<space_goal_plan_item::ActiveModel>), GoalError> {
    let mut created_refs = Vec::new();
    let mut item_task_ids = Vec::with_capacity(sources.cleaned.items.len());
    let mut item_rows = Vec::with_capacity(sources.cleaned.items.len());
    for (position, item) in sources.cleaned.items.iter().enumerate() {
        let (task_id, row_model) = materialize_one_item(
            write,
            ctx,
            (&sources, &item_task_ids, &mut created_refs),
            (plan_id, position, item),
        )
        .await?;
        item_task_ids.push(task_id);
        item_rows.push(row_model);
    }
    Ok((created_refs, item_rows))
}

async fn materialize_one_item(
    write: &mut Write<'_>,
    (caller, space, row, pursuit): (&Caller, &AuthorizedSpace, &space_goal::Model, &Pursuit),
    (sources, item_task_ids, created_refs): (
        &MaterializeSources<'_>,
        &[Uuid],
        &mut Vec<GoalPlanTaskRef>,
    ),
    (plan_id, position, item): (Uuid, usize, &CleanedItem),
) -> Result<(Uuid, space_goal_plan_item::ActiveModel), GoalError> {
    let space_id = space.space.id.to_string();
    let (task_id, created, follows_up_id, for_person_id, brief) =
        if let Some(existing_id) = item.existing_task_id {
            let base = sources.base_items.get(&existing_id);
            let _ = sources
                .locked_tasks
                .get(&existing_id)
                .ok_or(GoalError::NotFound)?;
            let for_person = item
                .for_person_id
                .or_else(|| base.map(|b| b.for_person_id))
                .unwrap_or(pursuit.row.sponsor_person_id);
            (
                existing_id,
                false,
                base.and_then(|b| b.follows_up_id),
                for_person,
                sources.existing_briefs.get(&existing_id).cloned().flatten(),
            )
        } else {
            let blockers = item
                .blocked_by
                .iter()
                .map(|blocker| match *blocker {
                    BlockerRef::Existing(id) => Some(id),
                    BlockerRef::ItemIndex(idx) => Some(item_task_ids[idx]),
                })
                .collect();
            let title = item.title.clone().ok_or(GoalError::NotFound)?;
            let brief = item.brief.clone().ok_or(GoalError::NotFound)?;
            let task =
                create_goal_planned_task(write, caller, &space_id, row, (title, brief, blockers))
                    .await
                    .map_err(|err| anyhow::anyhow!("{err}"))?;
            created_refs.push(task_ref(&task));
            let for_person = item.for_person_id.unwrap_or(pursuit.row.sponsor_person_id);
            (task.id, true, item.follows_up_id, for_person, None)
        };
    Ok((
        task_id,
        space_goal_plan_item::ActiveModel {
            plan_id: Set(plan_id),
            task_id: Set(task_id),
            tenant_id: Set(row.tenant_id),
            position: Set(position as i32),
            milestone_number: Set(item.milestone_number),
            for_person_id: Set(for_person_id),
            follows_up_id: Set(follows_up_id),
            brief: Set(brief),
            created: Set(created),
        },
    ))
}

async fn insert_plan_items(
    tx: &DatabaseTransaction,
    row: &space_goal::Model,
    plan_id: Uuid,
    cleaned: &CleanedPlanRevision,
    item_rows: &[space_goal_plan_item::ActiveModel],
) -> Result<(), GoalError> {
    GoalPlanItemRepository::builder()
        .connection(tx)
        .build()
        .insert_many(item_rows.to_vec())
        .await?;
    let mut item_checks = Vec::new();
    for (row_model, cleaned_item) in item_rows.iter().zip(&cleaned.items) {
        let task_id = row_model.task_id.clone().unwrap();
        for &(check_id, verifies) in &cleaned_item.checks {
            item_checks.push(space_goal_plan_item_check::ActiveModel {
                plan_id: Set(plan_id),
                task_id: Set(task_id),
                tenant_id: Set(row.tenant_id),
                check_id: Set(check_id),
                verifies: Set(verifies),
            });
        }
    }
    GoalPlanItemCheckRepository::builder()
        .connection(tx)
        .build()
        .insert_many(item_checks)
        .await?;
    Ok(())
}

struct DropSources<'a> {
    dropped_ids: &'a [Uuid],
    descendants: &'a HashMap<Uuid, Vec<Uuid>>,
    tasks: &'a mut HashMap<Uuid, space_task::Model>,
}

async fn settle_dropped_tasks(
    write: &mut Write<'_>,
    caller: &Caller,
    (row, pursuit, plan): (&space_goal::Model, &Pursuit, &space_goal_plan::Model),
    sources: DropSources<'_>,
    (before_flags, now): (&HashMap<Uuid, Vec<TaskFlag>>, DateTime<Utc>),
) -> Result<(Vec<GoalPlanTaskRef>, Vec<GoalPlanTaskRef>), GoalError> {
    let DropSources {
        dropped_ids,
        descendants,
        tasks,
    } = sources;
    let pre_states: HashMap<Uuid, String> = dropped_ids
        .iter()
        .filter_map(|id| Some((*id, tasks.get(id)?.state.clone())))
        .collect();
    let drop_reason = format!("dropped from {}'s plan", pursuit.agent.name);
    let mut drops = Vec::new();
    let mut canceled = Vec::new();
    let mut flagged = Vec::new();
    for &dropped_id in dropped_ids {
        match pre_states.get(&dropped_id).map(String::as_str) {
            Some("planned") => {
                drops.push(drop_model(plan.id, dropped_id, row.tenant_id, "canceled"));
                let task_ref = cancel_dropped_planned(
                    write,
                    caller,
                    (dropped_id, &drop_reason, now),
                    (descendants, tasks),
                )
                .await?;
                canceled.push(task_ref);
            }
            Some("working" | "waiting") => {
                drops.push(drop_model(plan.id, dropped_id, row.tenant_id, "left_out"));
                let task = tasks.get(&dropped_id).ok_or(GoalError::NotFound)?;
                flagged.push((dropped_id, task_ref(task)));
                queue_left_out_arrival(write, caller, (row, plan, task), now)?;
            }
            _ => {}
        }
    }
    GoalPlanDropRepository::builder()
        .connection(write.transaction())
        .build()
        .insert_many(drops)
        .await?;
    record_left_out_flags(
        write,
        (&caller.tenant_id, &pursuit.agent.name),
        FlagSources {
            flagged: &flagged,
            before_flags,
            tasks,
        },
        now,
    )
    .await?;
    Ok((canceled, flagged.into_iter().map(|(_, r)| r).collect()))
}

async fn cancel_dropped_planned(
    write: &mut Write<'_>,
    caller: &Caller,
    (dropped_id, drop_reason, now): (Uuid, &str, DateTime<Utc>),
    (descendants, tasks): (
        &HashMap<Uuid, Vec<Uuid>>,
        &mut HashMap<Uuid, space_task::Model>,
    ),
) -> Result<GoalPlanTaskRef, GoalError> {
    let mut task = tasks.get(&dropped_id).cloned().ok_or(GoalError::NotFound)?;
    let reference = task_ref(&task);
    if task.state != "planned" {
        return Ok(reference);
    }
    let now_ms = now.timestamp_millis();
    let now_tz = now.fixed_offset();
    change_state(
        &mut task,
        TaskState::Canceled,
        Some(drop_reason.into()),
        caller,
        now_ms,
    )
    .map_err(|err| anyhow::anyhow!("{err}"))?;
    let updated = task
        .into_active_model()
        .reset_all()
        .update(write.transaction())
        .await?;
    task_event(
        write,
        &caller.tenant_id,
        &updated,
        (TASK_CANCELED, "planned"),
        now_ms,
    )
    .map_err(GoalError::Internal)?;
    let desc_rows: Vec<_> = descendants
        .get(&dropped_id)
        .into_iter()
        .flatten()
        .filter_map(|id| tasks.get(id).cloned())
        .collect();
    for desc in &desc_rows {
        if desc.state == "planned"
            && let Some(entry) = tasks.get_mut(&desc.id)
        {
            entry.state = "canceled".into();
        }
    }
    finish_canceled_task(
        write,
        &caller.tenant_id,
        Some(caller),
        (&updated, desc_rows),
        (now_ms, now_tz),
    )
    .await
    .map_err(GoalError::Internal)?;
    Ok(reference)
}

fn queue_left_out_arrival(
    write: &mut Write<'_>,
    caller: &Caller,
    (row, plan, task): (
        &space_goal::Model,
        &space_goal_plan::Model,
        &space_task::Model,
    ),
    now: DateTime<Utc>,
) -> Result<(), GoalError> {
    if let (Some(agent), session) = cancel_target(task) {
        let arrival = NewArrival::not_in_plan(
            (task.space_id, agent),
            (task.id, plan.id),
            require_stored_id(caller.person_id())?,
            session,
            now.fixed_offset(),
        );
        write.queue_arrival(row.tenant_id, arrival);
    }
    Ok(())
}

struct FlagSources<'a> {
    flagged: &'a [(Uuid, GoalPlanTaskRef)],
    before_flags: &'a HashMap<Uuid, Vec<TaskFlag>>,
    tasks: &'a HashMap<Uuid, space_task::Model>,
}

async fn record_left_out_flags(
    write: &mut Write<'_>,
    (tenant, agent_name): (&str, &str),
    sources: FlagSources<'_>,
    now: DateTime<Utc>,
) -> Result<(), GoalError> {
    let FlagSources {
        flagged,
        before_flags,
        tasks,
    } = sources;
    let now_ms = now.timestamp_millis();
    for (id, _) in flagged {
        let task = tasks.get(id).ok_or(GoalError::NotFound)?;
        let before = before_flags.get(id).map(Vec::as_slice).unwrap_or(&[]);
        let mut after = current_flags(write, task, now_ms)
            .await
            .map_err(GoalError::Internal)?;
        after.push(TaskFlag {
            kind: TaskFlagKind::NotInPlan,
            words: format!("left out of {agent_name}'s plan"),
        });
        record_flag_change(write, tenant, task, (before, &after), now)
            .map_err(GoalError::Internal)?;
    }
    Ok(())
}

async fn record_restored_flag_changes(
    write: &mut Write<'_>,
    (row, items): (&space_goal::Model, &[CleanedItem]),
    (tasks, before_flags): (
        &HashMap<Uuid, space_task::Model>,
        &HashMap<Uuid, Vec<TaskFlag>>,
    ),
    now: DateTime<Utc>,
) -> Result<(), GoalError> {
    let now_ms = now.timestamp_millis();
    let tenant = row.tenant_id.to_string();
    for item in items {
        let Some(id) = item.existing_task_id else {
            continue;
        };
        let Some(task) = tasks
            .get(&id)
            .filter(|t| matches!(t.state.as_str(), "working" | "waiting"))
        else {
            continue;
        };
        let before = before_flags.get(&id).map(Vec::as_slice).unwrap_or(&[]);
        if !before.iter().any(|f| f.kind == TaskFlagKind::NotInPlan) {
            continue;
        }
        let after = current_flags(write, task, now_ms)
            .await
            .map_err(GoalError::Internal)?;
        record_flag_change(write, &tenant, task, (before, &after), now)
            .map_err(GoalError::Internal)?;
    }
    Ok(())
}

fn drop_model(
    plan_id: Uuid,
    task_id: Uuid,
    tenant_id: Uuid,
    outcome: &str,
) -> space_goal_plan_drop::ActiveModel {
    space_goal_plan_drop::ActiveModel {
        plan_id: Set(plan_id),
        task_id: Set(task_id),
        tenant_id: Set(tenant_id),
        outcome: Set(outcome.into()),
    }
}

fn record_plan_event(
    write: &mut Write<'_>,
    caller: &Caller,
    row: &space_goal::Model,
    plan: &space_goal_plan::Model,
    (created, canceled, flagged): (&[GoalPlanTaskRef], &[GoalPlanTaskRef], &[GoalPlanTaskRef]),
) {
    let metadata = BTreeMap::from([
        ("plan_id".into(), json!(plan.id)),
        ("number".into(), json!(plan.number)),
        ("base".into(), json!(plan.base)),
        (
            "created".into(),
            json!(created.iter().map(|t| &t.key).collect::<Vec<_>>()),
        ),
        (
            "canceled".into(),
            json!(canceled.iter().map(|t| &t.key).collect::<Vec<_>>()),
        ),
        (
            "flagged".into(),
            json!(flagged.iter().map(|t| &t.key).collect::<Vec<_>>()),
        ),
    ]);
    write.record_metadata(
        WriteOperation::RevisePlan,
        &caller.tenant_id,
        vec![object_refs("goal", row.id, Some(row.space_id))],
        metadata,
    );
}

async fn build_recorded_plan_revision(
    tx: &DatabaseTransaction,
    state: &LibraryState,
    goal: &space_goal::Model,
    plan: &space_goal_plan::Model,
    base_plan: Option<&space_goal_plan::Model>,
) -> Result<RecordedPlanRevision, GoalError> {
    let built = build_goal_plan(tx, state, goal, plan).await?;
    let current_items = GoalPlanItemRepository::builder()
        .connection(tx)
        .build()
        .for_plan(plan.id)
        .await?;
    let base_items = load_base_items_vec(tx, base_plan).await?;
    let diff = compute_diff(&base_items, &current_items);
    let drops = GoalPlanDropRepository::builder()
        .connection(tx)
        .build()
        .for_plan(plan.id)
        .await?;
    let tasks = load_revision_tasks(tx, &current_items, &drops).await?;
    let created = current_items
        .iter()
        .filter(|i| i.created)
        .filter_map(|i| tasks.get(&i.task_id).map(task_ref))
        .collect();
    let canceled = drops_of_outcome(&drops, &tasks, "canceled");
    let flagged = drops_of_outcome(&drops, &tasks, "left_out");
    let say = match plan.round_cap {
        Some(cap) => format!("Plan rev {} recorded · round cap {cap}.", plan.number),
        None => format!("Plan rev {} recorded · no round cap stated.", plan.number),
    };
    Ok(RecordedPlanRevision {
        plan: built,
        created,
        canceled,
        flagged,
        diff,
        say,
    })
}

async fn load_base_items_vec(
    tx: &DatabaseTransaction,
    base_plan: Option<&space_goal_plan::Model>,
) -> Result<Vec<space_goal_plan_item::Model>, GoalError> {
    Ok(match base_plan {
        Some(base) => {
            GoalPlanItemRepository::builder()
                .connection(tx)
                .build()
                .for_plan(base.id)
                .await?
        }
        None => Vec::new(),
    })
}

async fn load_revision_tasks(
    tx: &DatabaseTransaction,
    current_items: &[space_goal_plan_item::Model],
    drops: &[space_goal_plan_drop::Model],
) -> Result<HashMap<Uuid, space_task::Model>, GoalError> {
    let mut task_ids: Vec<Uuid> = current_items
        .iter()
        .filter(|i| i.created)
        .map(|i| i.task_id)
        .collect();
    task_ids.extend(drops.iter().map(|d| d.task_id));
    Ok(TaskRepository::builder()
        .connection(tx)
        .build()
        .by_ids(&task_ids)
        .await?
        .into_iter()
        .map(|t| (t.id, t))
        .collect())
}

fn drops_of_outcome(
    drops: &[space_goal_plan_drop::Model],
    tasks: &HashMap<Uuid, space_task::Model>,
    outcome: &str,
) -> Vec<GoalPlanTaskRef> {
    drops
        .iter()
        .filter(|d| d.outcome == outcome)
        .filter_map(|d| tasks.get(&d.task_id).map(task_ref))
        .collect()
}

fn compute_diff(
    base: &[space_goal_plan_item::Model],
    current: &[space_goal_plan_item::Model],
) -> PlanRevisionDiff {
    let base_map: HashMap<Uuid, (usize, Option<i64>)> = base
        .iter()
        .enumerate()
        .map(|(pos, item)| (item.task_id, (pos, item.milestone_number)))
        .collect();
    let mut kept = 0_usize;
    let mut same_milestone_positions = Vec::new();
    for item in current {
        if let Some(&(base_pos, base_ms)) = base_map.get(&item.task_id) {
            kept += 1;
            if base_ms == item.milestone_number {
                same_milestone_positions.push(base_pos);
            }
        }
    }
    let added = current.len() - kept;
    let dropped = base.len() - kept;
    let moved = kept - longest_increasing_subsequence(&same_milestone_positions);
    let words = if base.is_empty() {
        format!("+{added}")
    } else {
        format!("+{added} · {moved} moved · {dropped} dropped")
    };
    PlanRevisionDiff {
        added,
        moved,
        dropped,
        words,
    }
}

fn longest_increasing_subsequence(values: &[usize]) -> usize {
    let mut tails = Vec::with_capacity(values.len());
    for &value in values {
        let idx = tails.partition_point(|&tail| tail < value);
        if idx == tails.len() {
            tails.push(value);
        } else {
            tails[idx] = value;
        }
    }
    tails.len()
}

struct LoadedPlanParts {
    milestones: Vec<space_goal_plan_milestone::Model>,
    milestone_checks: Vec<space_goal_plan_milestone_check::Model>,
    items: Vec<space_goal_plan_item::Model>,
    item_checks: Vec<space_goal_plan_item_check::Model>,
    check_numbers: HashMap<Uuid, i64>,
    rev1_tasks: HashSet<Uuid>,
}

async fn load_plan_parts(
    tx: &DatabaseTransaction,
    goal_id: Uuid,
    plan: &space_goal_plan::Model,
) -> Result<LoadedPlanParts, GoalError> {
    let milestones = GoalPlanMilestoneRepository::builder()
        .connection(tx)
        .build()
        .for_plan(plan.id)
        .await?;
    let milestone_checks = GoalPlanMilestoneCheckRepository::builder()
        .connection(tx)
        .build()
        .for_plan(plan.id)
        .await?;
    let items = GoalPlanItemRepository::builder()
        .connection(tx)
        .build()
        .for_plan(plan.id)
        .await?;
    let item_checks = GoalPlanItemCheckRepository::builder()
        .connection(tx)
        .build()
        .for_plan(plan.id)
        .await?;
    let check_numbers = GoalCheckRepository::builder()
        .connection(tx)
        .build()
        .for_goal(goal_id)
        .await?
        .into_iter()
        .map(|c| (c.id, c.number))
        .collect();
    let rev1_tasks = load_rev1_tasks(tx, goal_id, plan, &items).await?;
    Ok(LoadedPlanParts {
        milestones,
        milestone_checks,
        items,
        item_checks,
        check_numbers,
        rev1_tasks,
    })
}

async fn load_rev1_tasks(
    tx: &DatabaseTransaction,
    goal_id: Uuid,
    plan: &space_goal_plan::Model,
    items: &[space_goal_plan_item::Model],
) -> Result<HashSet<Uuid>, GoalError> {
    if plan.number <= 1 {
        return Ok(items.iter().map(|i| i.task_id).collect());
    }
    let Some(rev1) = GoalPlanRepository::builder()
        .connection(tx)
        .build()
        .at_number(goal_id, 1)
        .await?
    else {
        return Ok(HashSet::new());
    };
    Ok(GoalPlanItemRepository::builder()
        .connection(tx)
        .build()
        .task_ids_for_plan(rev1.id)
        .await?
        .into_iter()
        .collect())
}

struct PlanTaskSources {
    tasks: HashMap<Uuid, space_task::Model>,
    latest_results: HashMap<Uuid, space_task_result::Model>,
    earliest_agents: HashMap<Uuid, Uuid>,
    agents: HashMap<Uuid, GoalAgent>,
    people: HashMap<String, String>,
}

async fn load_plan_task_sources(
    tx: &DatabaseTransaction,
    state: &LibraryState,
    goal: &space_goal::Model,
    plan: &space_goal_plan::Model,
    items: &[space_goal_plan_item::Model],
) -> Result<PlanTaskSources, GoalError> {
    let task_ids: Vec<Uuid> = items
        .iter()
        .flat_map(|i| [Some(i.task_id), i.follows_up_id])
        .flatten()
        .collect();
    let tasks: HashMap<Uuid, space_task::Model> = TaskRepository::builder()
        .connection(tx)
        .build()
        .by_ids(&task_ids)
        .await?
        .into_iter()
        .map(|t| (t.id, t))
        .collect();
    let done_ids: Vec<Uuid> = tasks
        .values()
        .filter(|t| t.state == "done" && t.result_version >= 1)
        .map(|t| t.id)
        .collect();
    let latest_results = TaskResultRepository::builder()
        .connection(tx)
        .build()
        .latest_for_tasks(&done_ids)
        .await?;
    let item_task_ids: Vec<Uuid> = items.iter().map(|i| i.task_id).collect();
    let earliest_agents = GoalPlanItemRepository::builder()
        .connection(tx)
        .build()
        .earliest_plan_agents(goal.id, &item_task_ids)
        .await?;
    let agent_ids: Vec<Uuid> = items
        .iter()
        .filter_map(|i| {
            tasks
                .get(&i.task_id)
                .and_then(|t| t.planner_agent_id)
                .or_else(|| earliest_agents.get(&i.task_id).copied())
                .or(Some(plan.agent_id))
        })
        .collect();
    let tenant = goal.tenant_id.to_string();
    let agents = named_agents(
        (tx, state),
        &tenant,
        &[goal.space_id],
        &unique_uuids(&agent_ids),
    )
    .await?;
    let person_ids: Vec<String> = items.iter().map(|i| i.for_person_id.to_string()).collect();
    let people = people_names(tx, &tenant, &person_ids).await?;
    Ok(PlanTaskSources {
        tasks,
        latest_results,
        earliest_agents,
        agents,
        people,
    })
}

async fn build_goal_plan(
    tx: &DatabaseTransaction,
    state: &LibraryState,
    goal: &space_goal::Model,
    plan: &space_goal_plan::Model,
) -> Result<GoalPlan, GoalError> {
    let parts = load_plan_parts(tx, goal.id, plan).await?;
    let sources = load_plan_task_sources(tx, state, goal, plan, &parts.items).await?;
    let built_milestones = build_milestones(
        &parts.milestones,
        &parts.milestone_checks,
        &parts.check_numbers,
    );
    let item_sources = ItemBuildSources {
        tasks: &sources.tasks,
        results: &sources.latest_results,
        earliest_agents: &sources.earliest_agents,
        plan_agent_id: plan.agent_id,
    };
    let built_items = build_items(
        &parts.items,
        (&parts.item_checks, &parts.check_numbers),
        &item_sources,
        (&sources.agents, &sources.people),
    )?;
    Ok(assemble_goal_plan(
        plan,
        built_milestones,
        built_items,
        (&parts.items, &parts.rev1_tasks),
    ))
}

fn assemble_goal_plan(
    plan: &space_goal_plan::Model,
    milestones: Vec<GoalPlanMilestone>,
    items: Vec<GoalPlanItem>,
    (raw_items, rev1_tasks): (&[space_goal_plan_item::Model], &HashSet<Uuid>),
) -> GoalPlan {
    let done_count = items.iter().filter(|i| i.done).count();
    let total_count = items.len();
    let discovered_count = if plan.number > 1 {
        raw_items
            .iter()
            .filter(|i| !rev1_tasks.contains(&i.task_id))
            .count()
    } else {
        0
    };
    let progress_words = if discovered_count > 0 {
        format!(
            "Plan rev {} · {done_count} of {total_count} items done · {discovered_count} discovered since rev 1",
            plan.number
        )
    } else {
        format!(
            "Plan rev {} · {done_count} of {total_count} items done",
            plan.number
        )
    };
    GoalPlan {
        id: plan.id,
        number: plan.number,
        base: plan.base,
        reason: plan.reason.clone(),
        round_cap: plan.round_cap,
        milestones,
        items,
        done_count,
        total_count,
        discovered_count,
        progress_words,
    }
}

fn build_milestones(
    milestones: &[space_goal_plan_milestone::Model],
    checks: &[space_goal_plan_milestone_check::Model],
    check_numbers: &HashMap<Uuid, i64>,
) -> Vec<GoalPlanMilestone> {
    milestones
        .iter()
        .map(|m| {
            let serves = checks
                .iter()
                .filter(|c| c.number == m.number)
                .filter_map(|c| check_ref(c.check_id, check_numbers))
                .collect();
            GoalPlanMilestone {
                number: m.number,
                key: format!("M{}", m.number),
                name: m.name.clone(),
                serves,
            }
        })
        .collect()
}

struct ItemBuildSources<'a> {
    tasks: &'a HashMap<Uuid, space_task::Model>,
    results: &'a HashMap<Uuid, space_task_result::Model>,
    earliest_agents: &'a HashMap<Uuid, Uuid>,
    plan_agent_id: Uuid,
}

fn build_items(
    items: &[space_goal_plan_item::Model],
    (item_checks, check_numbers): (&[space_goal_plan_item_check::Model], &HashMap<Uuid, i64>),
    sources: &ItemBuildSources<'_>,
    (agents, people): (&HashMap<Uuid, GoalAgent>, &HashMap<String, String>),
) -> Result<Vec<GoalPlanItem>, GoalError> {
    items
        .iter()
        .map(|item| {
            build_one_item(
                item,
                (item_checks, check_numbers),
                sources,
                (agents, people),
            )
        })
        .collect()
}

fn build_one_item(
    item: &space_goal_plan_item::Model,
    (item_checks, check_numbers): (&[space_goal_plan_item_check::Model], &HashMap<Uuid, i64>),
    sources: &ItemBuildSources<'_>,
    (agents, people): (&HashMap<Uuid, GoalAgent>, &HashMap<String, String>),
) -> Result<GoalPlanItem, GoalError> {
    let ItemBuildSources { tasks, results, .. } = sources;
    let task = tasks
        .get(&item.task_id)
        .ok_or_else(|| anyhow::anyhow!("Missing planned task"))?;
    let key = format_key(KeyKind::Task, task.number);
    let state = TaskState::try_from(task.state.as_str())
        .map_err(|_| anyhow::anyhow!("Invalid task state"))?;
    let done = task.state == "done"
        && results
            .get(&task.id)
            .filter(|r| r.version == task.result_version)
            .is_some_and(|r| r.review_state == "accepted" || r.used_by_agent_id.is_some());
    let (planned_by, planned_by_words) = item_planner(task, sources, agents)?;
    let for_name = people
        .get(&item.for_person_id.to_string())
        .cloned()
        .ok_or_else(|| anyhow::anyhow!("Missing plan item person"))?;
    let follows_up = item
        .follows_up_id
        .and_then(|id| tasks.get(&id))
        .map(task_ref);
    let follows_up_words = follows_up.as_ref().map(|t| format!("from {}", t.key));
    let (serves, verifies) = item_check_refs(task.id, item_checks, check_numbers);
    let words = item_words(
        (&key, &task.title, state, done),
        (&verifies, &serves),
        follows_up_words.as_deref(),
        &planned_by_words,
    );
    Ok(GoalPlanItem {
        task_id: encode_task_id(task.random_id),
        key,
        title: task.title.clone(),
        brief: task.brief.clone().or_else(|| item.brief.clone()),
        milestone: item.milestone_number.map(|n| format!("M{n}")),
        for_person: PersonRef {
            id: item.for_person_id,
            name: for_name,
        },
        follows_up,
        follows_up_words,
        planned_by,
        planned_by_words,
        serves,
        verifies,
        done,
        state,
        words,
    })
}

fn item_planner(
    task: &space_task::Model,
    sources: &ItemBuildSources<'_>,
    agents: &HashMap<Uuid, GoalAgent>,
) -> Result<(GoalAgent, String), GoalError> {
    let planner_id = task
        .planner_agent_id
        .or_else(|| sources.earliest_agents.get(&task.id).copied())
        .unwrap_or(sources.plan_agent_id);
    let planned_by = agents
        .get(&planner_id)
        .cloned()
        .ok_or_else(|| anyhow::anyhow!("Missing planning agent"))?;
    let words = format!("Planned by {}", planned_by.name);
    Ok((planned_by, words))
}

fn item_check_refs(
    task_id: Uuid,
    item_checks: &[space_goal_plan_item_check::Model],
    check_numbers: &HashMap<Uuid, i64>,
) -> (Vec<GoalPlanCheckRef>, Vec<GoalPlanCheckRef>) {
    let mut serves = Vec::new();
    let mut verifies = Vec::new();
    for c in item_checks.iter().filter(|c| c.task_id == task_id) {
        if let Some(cref) = check_ref(c.check_id, check_numbers) {
            if c.verifies {
                verifies.push(cref);
            } else {
                serves.push(cref);
            }
        }
    }
    (serves, verifies)
}

fn item_words(
    (key, title, state, done): (&str, &str, TaskState, bool),
    (verifies, serves): (&[GoalPlanCheckRef], &[GoalPlanCheckRef]),
    follows_up_words: Option<&str>,
    planned_by_words: &str,
) -> String {
    let mut parts = vec![format!("{key} · {title}")];
    if !verifies.is_empty() {
        let keys: Vec<_> = verifies.iter().map(|c| c.key.as_str()).collect();
        parts.push(format!("verifies {}", keys.join(", ")));
    }
    if !serves.is_empty() {
        let keys: Vec<_> = serves.iter().map(|c| c.key.as_str()).collect();
        parts.push(format!("serves {}", keys.join(", ")));
    }
    if let Some(from) = follows_up_words {
        parts.push(from.to_owned());
    }
    parts.push(planned_by_words.to_owned());
    let status = if done {
        "done"
    } else {
        match state {
            TaskState::Planned => "planned",
            TaskState::Working => "working",
            TaskState::Waiting => "waiting",
            TaskState::Done => "to review",
            TaskState::Failed => "failed",
            TaskState::Canceled => "canceled",
        }
    };
    parts.push(status.to_owned());
    parts.join(" · ")
}

fn check_ref(check_id: Uuid, numbers: &HashMap<Uuid, i64>) -> Option<GoalPlanCheckRef> {
    numbers.get(&check_id).map(|&number| GoalPlanCheckRef {
        id: check_id,
        key: format_key(KeyKind::Check, number),
    })
}

fn task_ref(task: &space_task::Model) -> GoalPlanTaskRef {
    GoalPlanTaskRef {
        task_id: encode_task_id(task.random_id),
        key: format_key(KeyKind::Task, task.number),
        title: task.title.clone(),
    }
}
