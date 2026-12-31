use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use chrono::{DateTime, Utc};
use lorebay_messages::message;
use sea_orm::{DatabaseTransaction, Set};
use serde_json::json;
use uuid::Uuid;

use super::change::{draft, goal_key, require_state};
use super::findings::readable_goal;
use super::finish::save_canceled_tasks;
use super::health;
use super::input::invalid;
use super::plan_input::{BlockerRef, CleanedItem, CleanedPlanRevision, clean_plan_input};
use super::pursuit::{Pursuit, PursuitTarget, enter, named_agents_and_sponsors, update_goal};
use super::rounds::{PursuerAction, require_pursuer};
use super::{
    GoalAgent, GoalError, GoalPlan, GoalPlanCheckRef, GoalPlanItem, GoalPlanMilestone,
    GoalPlanTaskRef, NewPlanRevision, PlanRevisionDiff, RecordedPlanRevision,
};
use crate::domain::agent_names::{
    agent_name, agent_names_for, qualified_agent_name, qualifies_for_caller, stored_agent_names,
};
use crate::domain::id::{encode_task_id, primary_key};
use crate::domain::key::{KeyKind, format_key};
use crate::domain::live::readable_live_tasks;
use crate::domain::people::people_names;
use crate::domain::request_arrivals::NewArrival;
use crate::domain::request_decide::live_database_now;
use crate::domain::short_links::{LinkKind, short_link};
use crate::domain::stored::{require_stored_id, stored_id};
use crate::domain::suggestions::next_unread_back_suggestion;
use crate::domain::suggestions::{
    address_goal_suggestion_in_plan, check_goal_suggestion_addressable,
};
use crate::domain::task_leases::{
    TaskFlag, TaskFlagKind, cancel_target, finish_canceled_task, flags_by_task,
    open_descendant_ids, record_flag_change, task_event,
};
use crate::domain::task_links::insert_blockers;
use crate::domain::task_snapshot;
use crate::domain::task_state::{TaskState, change_state};
use crate::domain::tasks::create_goal_planned_tasks;
use crate::entity::space_member_suggestion;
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
    messages,
};

/// Replaces the goal's plan with a new full revision from its current pursuing agent.
/// Returns the goal's ID and the revision's; read it with `read_plan_revision` after the commit.
pub async fn revise_plan(
    write: &mut Write<'_>,
    caller: &Caller,
    target: PursuitTarget<'_>,
    mut input: NewPlanRevision,
) -> Result<(Uuid, Uuid), GoalError> {
    let addresses = input.addresses.take();
    if addresses.is_some()
        && !write
            .state()
            .settings()
            .released
            .contains(crate::SUGGESTIONS_SURFACE)
    {
        return Err(Box::new(crate::SuggestionError::Unsupported).into());
    }
    let (_, row) = enter(write, caller, target, WriteOperation::RevisePlan).await?;
    require_state(write, &row).await?;
    let pursuit = require_pursuer(write, caller, (&row, PursuerAction::Plan)).await?;
    let addressed = check_plan_addressed(write.transaction(), &row, addresses.as_deref()).await?;
    apply_plan_revision(write, caller, (&row, &pursuit, addressed.as_ref()), input).await
}

async fn check_plan_addressed(
    tx: &DatabaseTransaction,
    row: &space_goal::Model,
    addresses: Option<&str>,
) -> Result<Option<space_member_suggestion::Model>, GoalError> {
    let Some(reference) = addresses else {
        return Ok(None);
    };
    let found = check_goal_suggestion_addressable(tx, row, reference)
        .await
        .map_err(Box::new)?;
    Ok(Some(found))
}

async fn apply_plan_revision(
    write: &mut Write<'_>,
    caller: &Caller,
    (row, pursuit, addressed): (
        &space_goal::Model,
        &Pursuit,
        Option<&space_member_suggestion::Model>,
    ),
    input: NewPlanRevision,
) -> Result<(Uuid, Uuid), GoalError> {
    let base_plan = load_checked_base_plan(write.transaction(), row, input.base).await?;
    let current_rev = input_base(base_plan.as_ref());
    let cleaned = prepare_cleaned_input(write, caller, row, input).await?;
    let base_items = load_base_items(write.transaction(), base_plan.as_ref()).await?;
    let dropped_ids = dropped_task_ids(&base_items, &cleaned.items);
    let kept = (&cleaned, &base_items);
    let locked = lock_plan_tasks(write.transaction(), kept, &dropped_ids).await?;
    let existing_briefs = resolve_existing_briefs(&cleaned.items, &base_items, &locked.tasks)?;
    let restored = restored_task_ids(
        write.transaction(),
        row.id,
        (&cleaned.items, &base_items),
        &locked.tasks,
    )
    .await?;
    let now = health::now(write)?;
    let plan = insert_plan_header(
        write,
        caller,
        row,
        (&cleaned, current_rev + 1, current_rev),
        now,
    )
    .await?;
    address_plan_suggestion(write, caller, plan.id, addressed, now).await?;
    let (created_refs, task_ids, item_rows) = materialize_items(
        write,
        (caller, row, pursuit),
        MaterializeSources {
            cleaned: &cleaned,
            base_items: &base_items,
            existing_briefs: &existing_briefs,
            locked_tasks: &locked.tasks,
        },
        plan.id,
    )
    .await?;
    let items = (&cleaned.items[..], &task_ids[..]);
    insert_plan_items(write.transaction(), (row, plan.id), items, item_rows).await?;
    settle_and_record_revision(
        write,
        caller,
        (row, pursuit, &plan),
        RevisionEffects {
            dropped_ids: &dropped_ids,
            locked: &locked,
            restored: &restored,
            created_refs: &created_refs,
        },
        now,
    )
    .await?;
    Ok((row.id, plan.id))
}

async fn address_plan_suggestion(
    write: &mut Write<'_>,
    caller: &Caller,
    plan_id: Uuid,
    addressed: Option<&space_member_suggestion::Model>,
    now: DateTime<Utc>,
) -> Result<(), GoalError> {
    let Some(found) = addressed else {
        return Ok(());
    };
    address_goal_suggestion_in_plan(write, caller, plan_id, found, now.fixed_offset())
        .await
        .map_err(Box::new)?;
    Ok(())
}

async fn load_checked_base_plan(
    tx: &DatabaseTransaction,
    row: &space_goal::Model,
    given_base: i64,
) -> Result<Option<space_goal_plan::Model>, GoalError> {
    if given_base < 0 {
        return Err(invalid(
            "base",
            message!(messages, "core-validation-failed-goal-plan-base"),
        ));
    }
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
    dropped_ids: &'a [Uuid],
    locked: &'a LockedPlanTasks,
    restored: &'a [Uuid],
    created_refs: &'a [GoalPlanTaskRef],
}

async fn settle_and_record_revision(
    write: &mut Write<'_>,
    caller: &Caller,
    (row, pursuit, plan): (&space_goal::Model, &Pursuit, &space_goal_plan::Model),
    effects: RevisionEffects<'_>,
    now: DateTime<Utc>,
) -> Result<(), GoalError> {
    let RevisionEffects {
        dropped_ids,
        locked,
        restored,
        created_refs,
    } = effects;
    let (canceled_refs, left_out) = settle_dropped_tasks(
        write,
        caller,
        (row, pursuit, plan),
        (dropped_ids, locked),
        now,
    )
    .await?;
    let flagged_refs: Vec<_> = left_out
        .iter()
        .map(|task| task_ref(task, write.state().settings()))
        .collect();
    record_plan_flag_changes(
        write,
        &pursuit.agent.name,
        (&left_out, restored, &locked.tasks),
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
    Ok(())
}

fn input_base(base: Option<&space_goal_plan::Model>) -> i64 {
    base.map_or(0, |plan| plan.number)
}

/// Reads a recorded plan revision with its diff and task outcomes, as `revise_plan` answers it.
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
                let reader = (tx, state, caller);
                build_recorded_plan_revision(reader, &row, &plan, base_plan.as_ref()).await
            },
        )
        .await
}

/// Loads the goal's current plan and any handover read-back prompt for `pursue_goal`.
pub(in crate::domain) async fn pursuit_plan_and_say(
    reader: (&DatabaseTransaction, &LibraryState, &Caller),
    cache: Option<&super::cache::GoalCache>,
    goal: &space_goal::Model,
    (current, previous): (&Pursuit, Option<&Pursuit>),
) -> Result<(Option<GoalPlan>, Option<String>), GoalError> {
    let (tx, ..) = reader;
    let owned_plan;
    let plan = match cache {
        Some(cache) => cache.latest_plan(),
        None => {
            owned_plan = GoalPlanRepository::builder()
                .connection(tx)
                .build()
                .latest_for_goal(goal.id)
                .await?;
            owned_plan.as_ref()
        }
    };
    let Some(plan) = plan else {
        return Ok((None, None));
    };
    let built = build_goal_plan(reader, cache, goal, plan).await?;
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
    Ok((Some(built.plan), say))
}

/// Single-task `not_in_plan` flag while a task is Working or Waiting and left out of the plan.
pub(in crate::domain) async fn not_in_plan_flag(
    (tx, caller): (&DatabaseTransaction, &Caller),
    space_id: Uuid,
    task_id: Uuid,
    goal_id: Uuid,
) -> Result<Option<TaskFlag>, GoalError> {
    let Some(agent_id) = GoalPlanRepository::builder()
        .connection(tx)
        .build()
        .left_out_agents(goal_id, &[task_id])
        .await?
        .remove(&task_id)
    else {
        return Ok(None);
    };
    let names = agent_names_for(tx, &caller.tenant_id, &[space_id], caller.person_id()).await?;
    Ok(Some(left_out_flag(&agent_name(&names, agent_id)?)))
}

fn left_out_flag(agent_name: &str) -> TaskFlag {
    TaskFlag {
        kind: TaskFlagKind::NotInPlan,
        words: format!("left out of {agent_name}'s plan"),
    }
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
        .left_out_agents(goal_id, &[row.id])
        .await?
        .remove(&row.id)
    else {
        return Ok(None);
    };
    let names = stored_agent_names(tx, &row.tenant_id.to_string(), &[row.space_id]).await?;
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
    let draft = draft(write.transaction(), row).await?;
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
        (tx, write.state(), caller),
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
    /// Open tasks planned or held anywhere under a dropped one.
    descendants: Vec<Uuid>,
}

/// Locks every task the revision reads or references, in ID order.
async fn lock_plan_tasks(
    tx: &DatabaseTransaction,
    (cleaned, base_items): (
        &CleanedPlanRevision,
        &HashMap<Uuid, space_goal_plan_item::Model>,
    ),
    dropped_ids: &[Uuid],
) -> Result<LockedPlanTasks, GoalError> {
    let descendants = open_descendant_ids(tx, dropped_ids).await?;
    // A carried follows-up is referenced again, so it locks with the rest.
    let carried = cleaned
        .items
        .iter()
        .filter_map(|item| base_items.get(&item.existing_task_id?)?.follows_up_id);
    let mut ids = [&cleaned.lock_task_ids[..], dropped_ids, &descendants].concat();
    ids.extend(carried);
    let tasks = TaskRepository::builder()
        .connection(tx)
        .build()
        .lock_no_key_update(&ids)
        .await?
        .into_iter()
        .map(|task| (task.id, task))
        .collect();
    Ok(LockedPlanTasks { tasks, descendants })
}

fn is_held(task: &space_task::Model) -> bool {
    matches!(task.state.as_str(), "working" | "waiting")
}

/// The held tasks this revision brings back into the plan.
async fn restored_task_ids(
    tx: &DatabaseTransaction,
    goal_id: Uuid,
    (items, base_items): (&[CleanedItem], &HashMap<Uuid, space_goal_plan_item::Model>),
    tasks: &HashMap<Uuid, space_task::Model>,
) -> Result<Vec<Uuid>, GoalError> {
    let back: Vec<_> = items
        .iter()
        .filter_map(|item| item.existing_task_id)
        .filter(|id| !base_items.contains_key(id) && tasks.get(id).is_some_and(is_held))
        .collect();
    let left_out = GoalPlanRepository::builder()
        .connection(tx)
        .build()
        .left_out_agents(goal_id, &back)
        .await?;
    Ok(left_out.into_keys().collect())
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
                    message!(messages, "core-validation-failed-goal-plan-existing-brief"),
                ));
            }
            (Some(_), _, None) => None,
            (None, Some(carried), None) => Some(carried.clone()),
            (None, None, Some(given)) => Some(given.clone()),
            (None, None, None) => {
                return Err(invalid(
                    format!("items.{idx}.brief"),
                    message!(
                        messages,
                        "core-validation-failed-goal-plan-existing-brief-required"
                    ),
                ));
            }
        };
        briefs.insert(task_id, stored);
    }
    Ok(briefs)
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
    (caller, row, pursuit): (&Caller, &space_goal::Model, &Pursuit),
    sources: MaterializeSources<'_>,
    plan_id: Uuid,
) -> Result<
    (
        Vec<GoalPlanTaskRef>,
        Vec<Uuid>,
        Vec<space_goal_plan_item::ActiveModel>,
    ),
    GoalError,
> {
    let items = &sources.cleaned.items;
    let content = items
        .iter()
        .filter(|item| item.existing_task_id.is_none())
        .map(|item| {
            let title = item.title.clone().ok_or(GoalError::NotFound)?;
            Ok((title, item.brief.clone().ok_or(GoalError::NotFound)?))
        })
        .collect::<Result<Vec<_>, GoalError>>()?;
    let created = create_goal_planned_tasks(write, caller, row, content)
        .await
        .map_err(anyhow::Error::from)?;
    let mut new_ids = created.iter().map(|task| task.id);
    let task_ids = items
        .iter()
        .map(|item| item.existing_task_id.or_else(|| new_ids.next()))
        .collect::<Option<Vec<_>>>()
        .ok_or(GoalError::NotFound)?;
    link_blockers(write, (items, &task_ids), (&created, sources.locked_tasks)).await?;
    let item_rows = items
        .iter()
        .zip(&task_ids)
        .enumerate()
        .map(|(position, (item, &task_id))| {
            let base = sources.base_items.get(&task_id);
            let for_person = item.for_person_id.or(base.map(|base| base.for_person_id));
            let follows_up = item_follows_up(position, (item, base), sources.locked_tasks)?;
            Ok(space_goal_plan_item::ActiveModel {
                plan_id: Set(plan_id),
                task_id: Set(task_id),
                tenant_id: Set(row.tenant_id),
                position: Set(position as i32),
                milestone_number: Set(item.milestone_number),
                for_person_id: Set(for_person.unwrap_or(pursuit.row.sponsor_person_id)),
                follows_up_id: Set(follows_up),
                brief: Set(sources.existing_briefs.get(&task_id).cloned().flatten()),
                created: Set(item.existing_task_id.is_none()),
            })
        })
        .collect::<Result<_, GoalError>>()?;
    let created_refs = created
        .iter()
        .map(|task| task_ref(task, write.state().settings()))
        .collect();
    Ok((created_refs, task_ids, item_rows))
}

fn item_follows_up(
    index: usize,
    (item, base): (&CleanedItem, Option<&space_goal_plan_item::Model>),
    locked: &HashMap<Uuid, space_task::Model>,
) -> Result<Option<Uuid>, GoalError> {
    match item.follows_up_id {
        // A new item's origin deleted before its row could lock is refused like one never there.
        Some(id) if !locked.contains_key(&id) => Err(invalid(
            format!("items.{index}.follows_up"),
            message!(messages, "core-validation-failed-goal-plan-task-in-space"),
        )),
        Some(id) => Ok(Some(id)),
        // A carried origin deleted since is cleared, as deleting a task clears it.
        None => Ok(base
            .and_then(|base| base.follows_up_id)
            .filter(|id| locked.contains_key(id))),
    }
}

async fn link_blockers(
    write: &mut Write<'_>,
    (items, task_ids): (&[CleanedItem], &[Uuid]),
    (created, locked): (&[space_task::Model], &HashMap<Uuid, space_task::Model>),
) -> Result<(), GoalError> {
    let created: HashMap<_, _> = created.iter().map(|task| (task.id, task)).collect();
    let mut links = Vec::new();
    for (index, (item, task_id)) in items.iter().zip(task_ids).enumerate() {
        // A blocker deleted before its row could lock is refused like one never there.
        let task = |id: &Uuid| {
            let found = created.get(id).copied().or_else(|| locked.get(id));
            found.ok_or_else(|| {
                invalid(
                    format!("items.{index}.blocked_by"),
                    message!(messages, "core-validation-failed-other-task"),
                )
            })
        };
        let blockers: BTreeSet<_> = item
            .blocked_by
            .iter()
            .map(|blocker| match *blocker {
                BlockerRef::Existing(id) => id,
                BlockerRef::ItemIndex(index) => task_ids[index],
            })
            .collect();
        for blocker in &blockers {
            links.push((task(task_id)?, task(blocker)?));
        }
    }
    insert_blockers(write, &links)
        .await
        .map_err(anyhow::Error::from)?;
    Ok(())
}

async fn insert_plan_items(
    tx: &DatabaseTransaction,
    (row, plan_id): (&space_goal::Model, Uuid),
    (items, task_ids): (&[CleanedItem], &[Uuid]),
    item_rows: Vec<space_goal_plan_item::ActiveModel>,
) -> Result<(), GoalError> {
    GoalPlanItemRepository::builder()
        .connection(tx)
        .build()
        .insert_many(item_rows)
        .await?;
    let mut item_checks = Vec::new();
    for (item, &task_id) in items.iter().zip(task_ids) {
        for &(check_id, verifies) in &item.checks {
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

/// Cancels the dropped Planned tasks and tells the agents of those left working.
async fn settle_dropped_tasks(
    write: &mut Write<'_>,
    caller: &Caller,
    (row, pursuit, plan): (&space_goal::Model, &Pursuit, &space_goal_plan::Model),
    (dropped_ids, locked): (&[Uuid], &LockedPlanTasks),
    now: DateTime<Utc>,
) -> Result<(Vec<GoalPlanTaskRef>, Vec<space_task::Model>), GoalError> {
    let dropped = || {
        dropped_ids
            .iter()
            .filter_map(|id| locked.tasks.get(id))
            .filter(|task| task.goal_id == Some(row.id))
    };
    let planned: Vec<_> = dropped()
        .filter(|task| task.state == "planned")
        .cloned()
        .collect();
    let left_out: Vec<_> = dropped().filter(|task| is_held(task)).cloned().collect();
    let drops = planned
        .iter()
        .map(|task| drop_model(plan.id, task.id, row.tenant_id, "canceled"))
        .chain(
            left_out
                .iter()
                .map(|task| drop_model(plan.id, task.id, row.tenant_id, "left_out")),
        )
        .collect();
    GoalPlanDropRepository::builder()
        .connection(write.transaction())
        .build()
        .insert_many(drops)
        .await?;
    for task in &left_out {
        queue_left_out_arrival(write, caller, (row, plan, task), now)?;
    }
    let dropper = (row.space_id, pursuit.row.agent_id);
    let canceled = cancel_dropped_planned(write, caller, dropper, (planned, now), locked).await?;
    Ok((canceled, left_out))
}

/// Cancels `roots` for the drop, and once everything planned under any of them.
async fn cancel_dropped_planned(
    write: &mut Write<'_>,
    caller: &Caller,
    (space_id, agent_id): (Uuid, Uuid),
    (mut roots, now): (Vec<space_task::Model>, DateTime<Utc>),
    locked: &LockedPlanTasks,
) -> Result<Vec<GoalPlanTaskRef>, GoalError> {
    if roots.is_empty() {
        return Ok(Vec::new());
    }
    let names = stored_agent_names(write.transaction(), &caller.tenant_id, &[space_id]).await?;
    let reason = super::words::plan_dropped_reason(agent_name(&names, agent_id)?);
    let now_ms = now.timestamp_millis();
    let references = roots
        .iter()
        .map(|task| task_ref(task, write.state().settings()))
        .collect();
    let root_ids: HashSet<_> = roots.iter().map(|task| task.id).collect();
    for task in &mut roots {
        change_state(
            task,
            TaskState::Canceled,
            Some(reason.clone()),
            caller,
            now_ms,
        )
        .map_err(anyhow::Error::from)?;
    }
    save_canceled_tasks(write.transaction(), &roots).await?;
    for task in &roots {
        task_event(
            write,
            &caller.tenant_id,
            task,
            (TASK_CANCELED, "planned"),
            now_ms,
        )
        .map_err(GoalError::Internal)?;
    }
    let below = locked
        .descendants
        .iter()
        .filter(|id| !root_ids.contains(id))
        .filter_map(|id| locked.tasks.get(id).cloned())
        .collect();
    finish_canceled_task(
        write,
        &caller.tenant_id,
        Some(caller),
        (&roots, below),
        (now_ms, now.fixed_offset()),
    )
    .await
    .map_err(GoalError::Internal)?;
    Ok(references)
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

/// Records the flag tasks gain by being left out and lose by coming back.
async fn record_plan_flag_changes(
    write: &mut Write<'_>,
    agent_name: &str,
    (left_out, restored, tasks): (
        &[space_task::Model],
        &[Uuid],
        &HashMap<Uuid, space_task::Model>,
    ),
    now: DateTime<Utc>,
) -> Result<(), GoalError> {
    let back = restored.iter().filter_map(|id| tasks.get(id));
    let changed: Vec<_> = left_out.iter().chain(back).cloned().collect();
    let flags = flags_by_task(write, &changed, now)
        .await
        .map_err(GoalError::Internal)?;
    for task in &changed {
        let without = flags.get(&task.id).cloned().unwrap_or_default();
        let mut with = without.clone();
        // The record keeps flag kinds only, so the current pursuer's name serves.
        with.push(left_out_flag(agent_name));
        let change = if restored.contains(&task.id) {
            (&with[..], &without[..])
        } else {
            (&without[..], &with[..])
        };
        record_flag_change(write, &task.tenant_id.to_string(), task, change, now)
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
    reader: (&DatabaseTransaction, &LibraryState, &Caller),
    goal: &space_goal::Model,
    plan: &space_goal_plan::Model,
    base_plan: Option<&space_goal_plan::Model>,
) -> Result<RecordedPlanRevision, GoalError> {
    let (tx, ..) = reader;
    let built = build_goal_plan(reader, None, goal, plan).await?;
    let current_items = built.every_item;
    let base_items = load_base_items_vec(tx, base_plan).await?;
    let diff = compute_diff((plan.base, &base_items), &current_items);
    let drops = GoalPlanDropRepository::builder()
        .connection(tx)
        .build()
        .for_plan(plan.id)
        .await?;
    let dropped: Vec<_> = drops.iter().map(|drop| drop.task_id).collect();
    let mut tasks = readable_tasks(reader, &dropped).await?;
    tasks.extend(built.readable_tasks);
    let created = current_items
        .iter()
        .filter(|i| i.created)
        .filter_map(|i| {
            tasks
                .get(&i.task_id)
                .map(|task| task_ref(task, reader.1.settings()))
        })
        .collect();
    let canceled = drops_of_outcome(&drops, &tasks, "canceled", reader.1.settings());
    let flagged = drops_of_outcome(&drops, &tasks, "left_out", reader.1.settings());
    let say = match plan.round_cap {
        Some(cap) => format!("Plan rev {} recorded · round cap {cap}.", plan.number),
        None => format!("Plan rev {} recorded · no round cap stated.", plan.number),
    };
    Ok(RecordedPlanRevision {
        next: next_unread_back_suggestion(reader.1, tx, reader.2, goal).await?,
        plan: built.plan,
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

async fn readable_tasks(
    (tx, state, caller): (&DatabaseTransaction, &LibraryState, &Caller),
    ids: &[Uuid],
) -> Result<HashMap<Uuid, space_task::Model>, GoalError> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    // A blocking request that ran out still reads as waiting until a write reconciles it.
    let db_now = live_database_now(tx).await?;
    let lease = state.settings().core.tasks.claim_lease;
    let snapshot = task_snapshot::for_tasks(tx, ids, db_now, lease).await?;
    let rows = TaskRepository::builder()
        .connection(tx)
        .snapshot(Some(snapshot))
        .build()
        .by_ids(ids)
        .await?;
    let readable = readable_live_tasks(state, tx, Some(caller), &rows).await?;
    Ok(rows
        .into_iter()
        .filter(|task| readable.contains(&task.id))
        .map(|task| (task.id, task))
        .collect())
}

fn drops_of_outcome(
    drops: &[space_goal_plan_drop::Model],
    tasks: &HashMap<Uuid, space_task::Model>,
    outcome: &str,
    settings: &crate::LibrarySettings,
) -> Vec<GoalPlanTaskRef> {
    drops
        .iter()
        .filter(|d| d.outcome == outcome)
        .filter_map(|d| tasks.get(&d.task_id).map(|task| task_ref(task, settings)))
        .collect()
}

pub(in crate::domain) fn compute_diff(
    (base_number, base): (i64, &[space_goal_plan_item::Model]),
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
    let words = if base_number == 0 {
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
    cache: Option<&super::cache::GoalCache>,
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
    let check_numbers = match cache {
        Some(cache) => cache.identities.iter().map(|c| (c.id, c.number)).collect(),
        None => GoalCheckRepository::builder()
            .connection(tx)
            .build()
            .for_goal(goal_id)
            .await?
            .into_iter()
            .map(|c| (c.id, c.number))
            .collect(),
    };
    let rev1_tasks = load_rev1_tasks(tx, cache, goal_id, plan, &items).await?;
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
    cache: Option<&super::cache::GoalCache>,
    goal_id: Uuid,
    plan: &space_goal_plan::Model,
    items: &[space_goal_plan_item::Model],
) -> Result<HashSet<Uuid>, GoalError> {
    if plan.number <= 1 {
        return Ok(items.iter().map(|i| i.task_id).collect());
    }
    let owned_rev1;
    let rev1 = match cache {
        Some(cache) => cache.plan_at_number(1),
        None => {
            owned_rev1 = GoalPlanRepository::builder()
                .connection(tx)
                .build()
                .at_number(goal_id, 1)
                .await?;
            owned_rev1.as_ref()
        }
    };
    let Some(rev1) = rev1 else {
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

struct BuiltPlan {
    /// The plan as the caller may read it.
    plan: GoalPlan,
    every_item: Vec<space_goal_plan_item::Model>,
    readable_tasks: HashMap<Uuid, space_task::Model>,
}

struct PlanTaskSources {
    tasks: HashMap<Uuid, space_task::Model>,
    latest_results: HashMap<Uuid, space_task_result::Model>,
    earliest_agents: HashMap<Uuid, Uuid>,
    agents: HashMap<Uuid, GoalAgent>,
    agent_sponsors: HashMap<Uuid, Uuid>,
    people: HashMap<String, String>,
}

async fn plan_tasks_map(
    reader: (&DatabaseTransaction, &LibraryState, &Caller),
    cache: Option<&super::cache::GoalCache>,
    task_ids: &[Uuid],
) -> Result<HashMap<Uuid, space_task::Model>, GoalError> {
    let Some(cache) = cache else {
        return readable_tasks(reader, task_ids).await;
    };
    let mut map: HashMap<Uuid, space_task::Model> = cache
        .tasks
        .iter()
        .filter(|t| cache.readable_task_ids.contains(&t.id) && task_ids.contains(&t.id))
        .map(|t| (t.id, t.clone()))
        .collect();
    let missing: Vec<_> = unique_uuids(task_ids)
        .into_iter()
        .filter(|id| !cache.tasks.iter().any(|t| t.id == *id))
        .collect();
    if !missing.is_empty() {
        map.extend(readable_tasks(reader, &missing).await?);
    }
    Ok(map)
}

async fn load_plan_actor_names(
    (tx, state, caller): (&DatabaseTransaction, &LibraryState, &Caller),
    cache: Option<&super::cache::GoalCache>,
    goal: &space_goal::Model,
    agent_ids: &[Uuid],
    items: &[space_goal_plan_item::Model],
) -> Result<
    (
        HashMap<Uuid, super::GoalAgent>,
        HashMap<Uuid, Uuid>,
        HashMap<String, String>,
    ),
    GoalError,
> {
    let tenant = goal.tenant_id.to_string();
    let unique_agents = unique_uuids(agent_ids);
    let (agents, agent_sponsors) = match cache {
        Some(cache) => {
            cache
                .named_agents_and_sponsors((tx, state), &tenant, &unique_agents, Some(caller))
                .await?
        }
        None => {
            named_agents_and_sponsors(
                (tx, state),
                &tenant,
                &[goal.space_id],
                &unique_agents,
                Some(caller),
            )
            .await?
        }
    };
    let person_ids: Vec<String> = items
        .iter()
        .map(|i| i.for_person_id.to_string())
        .chain(agent_sponsors.values().map(Uuid::to_string))
        .collect();
    let people = match cache {
        Some(cache) => cache.people_names(tx, &tenant, &person_ids).await?,
        None => people_names(tx, &tenant, &person_ids).await?,
    };
    Ok((agents, agent_sponsors, people))
}

async fn load_plan_task_sources(
    reader @ (tx, _, _): (&DatabaseTransaction, &LibraryState, &Caller),
    cache: Option<&super::cache::GoalCache>,
    goal: &space_goal::Model,
    plan: &space_goal_plan::Model,
    items: &[space_goal_plan_item::Model],
) -> Result<PlanTaskSources, GoalError> {
    let task_ids: Vec<Uuid> = items
        .iter()
        .flat_map(|i| [Some(i.task_id), i.follows_up_id])
        .flatten()
        .collect();
    let tasks = plan_tasks_map(reader, cache, &task_ids).await?;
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
    let (agents, agent_sponsors, people) =
        load_plan_actor_names(reader, cache, goal, &agent_ids, items).await?;
    Ok(PlanTaskSources {
        tasks,
        latest_results,
        earliest_agents,
        agents,
        agent_sponsors,
        people,
    })
}

async fn build_goal_plan(
    reader: (&DatabaseTransaction, &LibraryState, &Caller),
    cache: Option<&super::cache::GoalCache>,
    goal: &space_goal::Model,
    plan: &space_goal_plan::Model,
) -> Result<BuiltPlan, GoalError> {
    let mut parts = load_plan_parts(reader.0, cache, goal.id, plan).await?;
    let sources = load_plan_task_sources(reader, cache, goal, plan, &parts.items).await?;
    let every_item = parts.items.clone();
    // An item the caller can't read is left out, as if it did not exist.
    parts
        .items
        .retain(|item| sources.tasks.contains_key(&item.task_id));
    let built_milestones = build_milestones(
        &parts.milestones,
        &parts.milestone_checks,
        &parts.check_numbers,
    );
    let item_sources = ItemBuildSources {
        settings: reader.1.settings(),
        tasks: &sources.tasks,
        results: &sources.latest_results,
        earliest_agents: &sources.earliest_agents,
        plan_agent_id: plan.agent_id,
        agents: &sources.agents,
        agent_sponsors: &sources.agent_sponsors,
        people: &sources.people,
    };
    let built_items = build_items(
        reader.2,
        &parts.items,
        (&parts.item_checks, &parts.check_numbers),
        &item_sources,
    )?;
    let plan = assemble_goal_plan(
        plan,
        built_milestones,
        built_items,
        (&parts.items, &parts.rev1_tasks),
    );
    Ok(BuiltPlan {
        plan,
        every_item,
        readable_tasks: sources.tasks,
    })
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
    settings: &'a crate::LibrarySettings,
    tasks: &'a HashMap<Uuid, space_task::Model>,
    results: &'a HashMap<Uuid, space_task_result::Model>,
    earliest_agents: &'a HashMap<Uuid, Uuid>,
    plan_agent_id: Uuid,
    agents: &'a HashMap<Uuid, GoalAgent>,
    agent_sponsors: &'a HashMap<Uuid, Uuid>,
    people: &'a HashMap<String, String>,
}

fn build_items(
    caller: &Caller,
    items: &[space_goal_plan_item::Model],
    (item_checks, check_numbers): (&[space_goal_plan_item_check::Model], &HashMap<Uuid, i64>),
    sources: &ItemBuildSources<'_>,
) -> Result<Vec<GoalPlanItem>, GoalError> {
    items
        .iter()
        .map(|item| build_one_item(caller, item, (item_checks, check_numbers), sources))
        .collect()
}

fn build_one_item(
    caller: &Caller,
    item: &space_goal_plan_item::Model,
    (item_checks, check_numbers): (&[space_goal_plan_item_check::Model], &HashMap<Uuid, i64>),
    sources: &ItemBuildSources<'_>,
) -> Result<GoalPlanItem, GoalError> {
    let ItemBuildSources {
        settings,
        tasks,
        results,
        people,
        ..
    } = sources;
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
    let (planned_by, planned_by_sponsor, planned_by_words) = item_planner(caller, task, sources)?;
    let for_name = people
        .get(&item.for_person_id.to_string())
        .cloned()
        .ok_or_else(|| anyhow::anyhow!("Missing plan item person"))?;
    let follows_up = item
        .follows_up_id
        .and_then(|id| tasks.get(&id))
        .map(|task| task_ref(task, settings));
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
        short_link: short_link(settings, LinkKind::Task, &task.link_token),
        title: task.title.clone(),
        brief: task.brief.clone().or_else(|| item.brief.clone()),
        milestone: item.milestone_number.map(|n| format!("M{n}")),
        for_person: PersonRef {
            id: item.for_person_id,
            name: for_name,
            former: false,
        },
        follows_up,
        follows_up_words,
        planned_by,
        planned_by_sponsor,
        planned_by_words,
        serves,
        verifies,
        done,
        state,
        words,
    })
}

fn item_planner(
    caller: &Caller,
    task: &space_task::Model,
    sources: &ItemBuildSources<'_>,
) -> Result<(GoalAgent, PersonRef, String), GoalError> {
    let planner_id = task
        .planner_agent_id
        .or_else(|| sources.earliest_agents.get(&task.id).copied())
        .unwrap_or(sources.plan_agent_id);
    let planned_by = sources
        .agents
        .get(&planner_id)
        .cloned()
        .ok_or_else(|| anyhow::anyhow!("Missing planning agent"))?;
    let sponsor_id = sources
        .agent_sponsors
        .get(&planner_id)
        .copied()
        .ok_or_else(|| anyhow::anyhow!("Missing planning agent sponsor"))?;
    let sponsor_name = sources
        .people
        .get(&sponsor_id.to_string())
        .cloned()
        .ok_or_else(|| anyhow::anyhow!("Missing planning agent sponsor"))?;
    let sponsor = PersonRef {
        id: sponsor_id,
        name: sponsor_name,
        former: false,
    };
    let reader_person = stored_id(caller.person_id());
    let addressed = if qualifies_for_caller(caller) {
        planned_by.name.clone()
    } else {
        let other = (Some(sponsor.id) != reader_person).then_some(sponsor.name.as_str());
        qualified_agent_name(&planned_by.name, other)
    };
    let words = format!("Planned by {addressed}");
    Ok((planned_by, sponsor, words))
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

fn task_ref(task: &space_task::Model, settings: &crate::LibrarySettings) -> GoalPlanTaskRef {
    GoalPlanTaskRef {
        task_id: encode_task_id(task.random_id),
        key: format_key(KeyKind::Task, task.number),
        short_link: short_link(settings, LinkKind::Task, &task.link_token),
        title: task.title.clone(),
    }
}

pub(super) async fn outline_plan(
    reader: (&DatabaseTransaction, &LibraryState, &Caller),
    cache: Option<&super::cache::GoalCache>,
    goal: &space_goal::Model,
) -> Result<Option<GoalPlan>, GoalError> {
    let owned_plan;
    let plan = match cache {
        Some(cache) => cache.latest_plan(),
        None => {
            owned_plan = GoalPlanRepository::builder()
                .connection(reader.0)
                .build()
                .latest_for_goal(goal.id)
                .await?;
            owned_plan.as_ref()
        }
    };
    let Some(plan) = plan else {
        return Ok(None);
    };
    Ok(Some(build_goal_plan(reader, cache, goal, plan).await?.plan))
}
