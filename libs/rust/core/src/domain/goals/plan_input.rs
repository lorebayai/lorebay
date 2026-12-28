use std::collections::{BTreeMap, HashMap, HashSet};

use lorebay_messages::{Value, message};
use lorebay_types::{Reference, is_id_shaped};
use sea_orm::DatabaseTransaction;
use uuid::Uuid;

use super::change::Draft;
use super::findings::check_by_reference;
use super::input::invalid;
use super::{GoalError, NewPlanItem, NewPlanMilestone, NewPlanRevision};
use crate::domain::live::readable_live_tasks;
use crate::domain::stored::stored_id;
use crate::domain::task_input::validate_one_line_form;
use crate::domain::task_links::{check_brief, check_link_counts, tasks_by_reference};
use crate::entity::{space_goal, space_goal_check, space_task};
use crate::repository::{MemberRepository, PersonRepository, unique_uuids};
use crate::{Caller, LibraryState, TaskSettings, TaskTitle, TextSanitizer, messages};

#[derive(Clone, Copy, Debug)]
pub(super) enum BlockerRef {
    Existing(Uuid),
    ItemIndex(usize),
}

pub(super) struct CleanedMilestone {
    pub number: i64,
    pub name: String,
    pub serves: Vec<Uuid>,
}

pub(super) struct CleanedItem {
    pub existing_task_id: Option<Uuid>,
    pub title: Option<TaskTitle>,
    pub brief: Option<String>,
    pub blocked_by: Vec<BlockerRef>,
    pub follows_up_id: Option<Uuid>,
    pub for_person_id: Option<Uuid>,
    pub milestone_number: Option<i64>,
    pub checks: Vec<(Uuid, bool)>,
}

pub(super) struct CleanedPlanRevision {
    pub reason: String,
    pub round_cap: Option<i64>,
    pub milestones: Vec<CleanedMilestone>,
    pub items: Vec<CleanedItem>,
    pub lock_task_ids: Vec<Uuid>,
}

pub(super) async fn clean_plan_input(
    reader: (&DatabaseTransaction, &LibraryState, &Caller),
    row: &space_goal::Model,
    (draft, identities, used_milestones): (&Draft, &[space_goal_check::Model], &[i64]),
    mut input: NewPlanRevision,
) -> Result<CleanedPlanRevision, GoalError> {
    check_plan_texts((reader.0, &reader.1.settings().core.texts), row, &mut input).await?;
    let reason = clean_reason(input.reason)?;
    if input.round_cap.is_some_and(|cap| cap < 1) {
        return Err(invalid(
            "round_cap",
            message!(messages, "core-validation-failed-goal-plan-round-cap"),
        ));
    }
    let limits = &reader.1.settings().core.tasks;
    check_plan_counts(limits, &input.milestones, &input.items)?;
    let milestones = clean_milestones((row, draft, identities), used_milestones, input.milestones)?;
    let (tasks, people) = resolve_references(reader, row, &input.items).await?;
    let links_per_task = limits.links_per_task;
    let (items, lock_task_ids) = clean_items(
        (row, draft, identities),
        (&milestones, &tasks, &people, links_per_task),
        input.items,
    )?;
    Ok(CleanedPlanRevision {
        reason,
        round_cap: input.round_cap,
        milestones,
        items,
        lock_task_ids,
    })
}

fn check_plan_counts(
    limits: &TaskSettings,
    milestones: &[NewPlanMilestone],
    items: &[NewPlanItem],
) -> Result<(), GoalError> {
    let max = limits.goal_plan_milestones;
    if milestones.len() > max {
        return Err(invalid(
            "milestones",
            message!(
                messages,
                "core-validation-failed-goal-plan-too-many-milestones",
                max = Value::Count(max as i64)
            ),
        ));
    }
    let max = limits.goal_plan_items;
    if items.len() > max {
        return Err(invalid(
            "items",
            message!(
                messages,
                "core-validation-failed-goal-plan-too-many-items",
                max = Value::Count(max as i64)
            ),
        ));
    }
    Ok(())
}

fn clean_reason(mut reason: String) -> Result<String, GoalError> {
    if reason.contains('\0') {
        return Err(invalid(
            "reason",
            message!(messages, "core-validation-failed-nul-byte"),
        ));
    }
    TextSanitizer::new().clean(&mut reason, "reason");
    validate_one_line_form(&reason).map_err(|_| {
        invalid(
            "reason",
            message!(messages, "core-validation-failed-goal-reason-line"),
        )
    })?;
    Ok(reason)
}

fn clean_milestones(
    (row, draft, identities): (&space_goal::Model, &Draft, &[space_goal_check::Model]),
    used_numbers: &[i64],
    milestones: Vec<NewPlanMilestone>,
) -> Result<Vec<CleanedMilestone>, GoalError> {
    let used: HashSet<i64> = used_numbers.iter().copied().collect();
    let mut next_number = used_numbers.iter().copied().max().unwrap_or(0) + 1;
    let mut seen = HashSet::new();
    let mut cleaned = Vec::with_capacity(milestones.len());
    for (idx, item) in milestones.into_iter().enumerate() {
        let number = match item.key {
            Some(key) => {
                let parsed = parse_milestone_key(&key)
                    .filter(|n| used.contains(n))
                    .ok_or_else(|| {
                        invalid(
                            format!("milestones.{idx}.key"),
                            message!(messages, "core-validation-failed-goal-plan-milestone-key"),
                        )
                    })?;
                if !seen.insert(parsed) {
                    return Err(invalid(
                        format!("milestones.{idx}.key"),
                        message!(
                            messages,
                            "core-validation-failed-goal-plan-milestone-twice",
                            key = Value::Text(key)
                        ),
                    ));
                }
                parsed
            }
            None => {
                let assigned = next_number;
                next_number += 1;
                seen.insert(assigned);
                assigned
            }
        };
        let mut name = item.name;
        if name.contains('\0') {
            return Err(invalid(
                format!("milestones.{idx}.name"),
                message!(messages, "core-validation-failed-nul-byte"),
            ));
        }
        TextSanitizer::new().clean(&mut name, &format!("milestones.{idx}.name"));
        validate_one_line_form(&name).map_err(|_| {
            invalid(
                format!("milestones.{idx}.name"),
                message!(messages, "core-validation-failed-goal-plan-milestone-name"),
            )
        })?;
        let serves = resolve_check_list(
            (row, draft, identities),
            &item.serves,
            &format!("milestones.{idx}.serves"),
        )?;
        cleaned.push(CleanedMilestone {
            number,
            name,
            serves,
        });
    }
    Ok(cleaned)
}

fn resolve_check_list(
    (row, draft, identities): (&space_goal::Model, &Draft, &[space_goal_check::Model]),
    refs: &[String],
    field: &str,
) -> Result<Vec<Uuid>, GoalError> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for reference in refs {
        let (_, check) = check_by_reference(row, draft, identities, reference, "check")
            .map_err(|err| remap_check_error(err, field))?;
        if seen.insert(check.check_id) {
            out.push(check.check_id);
        }
    }
    Ok(out)
}

fn remap_check_error(error: GoalError, field: &str) -> GoalError {
    match error {
        GoalError::Validation { detail, .. } => invalid(field, detail),
        other => other,
    }
}

async fn resolve_references(
    reader: (&DatabaseTransaction, &LibraryState, &Caller),
    row: &space_goal::Model,
    items: &[NewPlanItem],
) -> Result<(HashMap<String, space_task::Model>, HashMap<String, Uuid>), GoalError> {
    let task_refs = collect_task_refs(items);
    let (tx, _, caller) = reader;
    let tasks = resolve_space_tasks(reader, row.space_id, &task_refs).await?;
    let people = resolve_active_people(tx, caller, row.space_id, items).await?;
    Ok((tasks, people))
}

fn collect_task_refs(items: &[NewPlanItem]) -> Vec<String> {
    let mut refs = Vec::new();
    for item in items {
        if let Some(task) = &item.task {
            refs.push(task.clone());
        }
        for blocker in &item.blocked_by {
            if !blocker.starts_with('#') {
                refs.push(blocker.clone());
            }
        }
        if let Some(follows_up) = &item.follows_up {
            refs.push(follows_up.clone());
        }
    }
    refs.sort_unstable();
    refs.dedup();
    refs
}

/// The tasks `references` name in this space, leaving out those the caller can't read.
async fn resolve_space_tasks(
    (tx, state, caller): (&DatabaseTransaction, &LibraryState, &Caller),
    space_id: Uuid,
    references: &[String],
) -> Result<HashMap<String, space_task::Model>, GoalError> {
    let found = tasks_by_reference(tx, &space_id.to_string(), references).await?;
    let rows: Vec<_> = found.iter().flatten().cloned().collect();
    let readable = readable_live_tasks(state, tx, Some(caller), &rows).await?;
    Ok(references
        .iter()
        .zip(found)
        .filter_map(|(reference, task)| {
            let task = task.filter(|task| readable.contains(&task.id))?;
            Some((reference.clone(), task))
        })
        .collect())
}

async fn resolve_active_people(
    tx: &DatabaseTransaction,
    caller: &Caller,
    space_id: Uuid,
    items: &[NewPlanItem],
) -> Result<HashMap<String, Uuid>, GoalError> {
    let refs: Vec<String> = items
        .iter()
        .filter_map(|item| item.for_person.clone())
        .collect();
    if refs.is_empty() {
        return Ok(HashMap::new());
    }
    let mut id_strings = Vec::new();
    let mut usernames = Vec::new();
    for reference in &refs {
        match Reference::parse(reference) {
            Reference::Id(id) => id_strings.push(id.to_string()),
            Reference::Name(name) if is_id_shaped(name) => {}
            Reference::Name(name) if !name.trim().is_empty() => usernames.push(name.to_owned()),
            Reference::Name(_) => {}
        }
    }
    let repo = PersonRepository::builder().connection(tx).build();
    let mut by_id_rows = repo.by_ids(&caller.tenant_id, &id_strings).await?;
    by_id_rows.retain(|p| p.removed_at.is_none());
    let by_username_rows = repo
        .active_by_usernames(&caller.tenant_id, &usernames)
        .await?;
    let all_ids: Vec<Uuid> = by_id_rows
        .iter()
        .chain(&by_username_rows)
        .map(|p| p.id)
        .collect();
    let active_members: HashSet<Uuid> = MemberRepository::builder()
        .connection(tx)
        .build()
        .active_sponsors_in_spaces(&[space_id], &unique_uuids(&all_ids))
        .await?
        .into_iter()
        .map(|m| m.account_id)
        .collect();
    let mut map = HashMap::new();
    for reference in refs {
        let matched = if let Some(id) = stored_id(&reference) {
            by_id_rows.iter().find(|p| p.id == id).map(|p| p.id)
        } else {
            by_username_rows
                .iter()
                .find(|p| p.username == reference)
                .map(|p| p.id)
        };
        if let Some(id) = matched.filter(|id| active_members.contains(id)) {
            map.insert(reference, id);
        }
    }
    Ok(map)
}

fn clean_items(
    (row, draft, identities): (&space_goal::Model, &Draft, &[space_goal_check::Model]),
    (milestones, tasks, people, links_per_task): (
        &[CleanedMilestone],
        &HashMap<String, space_task::Model>,
        &HashMap<String, Uuid>,
        usize,
    ),
    items: Vec<NewPlanItem>,
) -> Result<(Vec<CleanedItem>, Vec<Uuid>), GoalError> {
    let mut seen_tasks = HashSet::new();
    let mut lock_ids = Vec::new();
    let mut cleaned = Vec::with_capacity(items.len());
    for (idx, item) in items.into_iter().enumerate() {
        let item = clean_one_item(
            (row, draft, identities),
            (milestones, tasks, people, links_per_task),
            (idx, &mut seen_tasks, &mut lock_ids),
            item,
        )?;
        cleaned.push(item);
    }
    Ok((cleaned, lock_ids))
}

struct CleanedItemExtras {
    milestone_number: Option<i64>,
    for_person_id: Option<Uuid>,
    checks: Vec<(Uuid, bool)>,
}

fn clean_one_item(
    (row, draft, identities): (&space_goal::Model, &Draft, &[space_goal_check::Model]),
    (milestones, tasks, people, links_per_task): (
        &[CleanedMilestone],
        &HashMap<String, space_task::Model>,
        &HashMap<String, Uuid>,
        usize,
    ),
    (idx, seen_tasks, lock_ids): (usize, &mut HashSet<Uuid>, &mut Vec<Uuid>),
    mut item: NewPlanItem,
) -> Result<CleanedItem, GoalError> {
    let milestone_number = item
        .milestone
        .as_deref()
        .map(|m| resolve_item_milestone(milestones, m, idx))
        .transpose()?;
    let for_person_id = item
        .for_person
        .as_deref()
        .map(|p| {
            people.get(p).copied().ok_or_else(|| {
                invalid(
                    format!("items.{idx}.for"),
                    message!(messages, "core-validation-failed-goal-plan-for-person"),
                )
            })
        })
        .transpose()?;
    let checks = merge_item_checks((row, draft, identities), idx, &item.serves, &item.verifies)?;
    let extras = CleanedItemExtras {
        milestone_number,
        for_person_id,
        checks,
    };
    if let Some(task_ref) = item.task.take() {
        return clean_existing_item(
            row,
            tasks,
            (idx, seen_tasks, lock_ids),
            (&task_ref, item, extras),
        );
    }
    clean_new_item((tasks, links_per_task), (idx, lock_ids), (item, extras))
}

fn clean_existing_item(
    row: &space_goal::Model,
    tasks: &HashMap<String, space_task::Model>,
    (idx, seen_tasks, lock_ids): (usize, &mut HashSet<Uuid>, &mut Vec<Uuid>),
    (task_ref, item, extras): (&str, NewPlanItem, CleanedItemExtras),
) -> Result<CleanedItem, GoalError> {
    let task = tasks
        .get(task_ref)
        .filter(|t| t.goal_id == Some(row.id))
        .ok_or_else(|| {
            invalid(
                format!("items.{idx}.task"),
                message!(messages, "core-validation-failed-goal-plan-task-in-goal"),
            )
        })?;
    if !seen_tasks.insert(task.id) {
        return Err(invalid(
            format!("items.{idx}.task"),
            message!(messages, "core-validation-failed-goal-plan-task-twice"),
        ));
    }
    if item.title.is_some() {
        return Err(invalid(
            format!("items.{idx}.title"),
            message!(messages, "core-validation-failed-goal-plan-existing-title"),
        ));
    }
    if !item.blocked_by.is_empty() {
        return Err(invalid(
            format!("items.{idx}.blocked_by"),
            message!(
                messages,
                "core-validation-failed-goal-plan-existing-blockers"
            ),
        ));
    }
    if item.follows_up.is_some() {
        return Err(invalid(
            format!("items.{idx}.follows_up"),
            message!(messages, "core-validation-failed-goal-plan-existing-origin"),
        ));
    }
    let brief = item
        .brief
        .map(|b| validate_brief_text(b, idx))
        .transpose()?;
    lock_ids.push(task.id);
    Ok(CleanedItem {
        existing_task_id: Some(task.id),
        title: None,
        brief,
        blocked_by: Vec::new(),
        follows_up_id: None,
        for_person_id: extras.for_person_id,
        milestone_number: extras.milestone_number,
        checks: extras.checks,
    })
}

fn clean_new_item(
    (tasks, links_per_task): (&HashMap<String, space_task::Model>, usize),
    (idx, lock_ids): (usize, &mut Vec<Uuid>),
    (item, extras): (NewPlanItem, CleanedItemExtras),
) -> Result<CleanedItem, GoalError> {
    let mut title = item.title.ok_or_else(|| {
        invalid(
            format!("items.{idx}.title"),
            message!(messages, "core-validation-failed-goal-plan-title-required"),
        )
    })?;
    TextSanitizer::new().clean(&mut title, &format!("items.{idx}.title"));
    let title = TaskTitle::try_from(title)
        .map_err(|err| invalid(format!("items.{idx}.title"), err.message()))?;
    let raw_brief = item.brief.ok_or_else(|| {
        invalid(
            format!("items.{idx}.brief"),
            message!(messages, "core-validation-failed-goal-plan-brief-required"),
        )
    })?;
    let brief = validate_brief_text(raw_brief, idx)?;
    let blocked_by =
        clean_new_blockers((tasks, links_per_task), (idx, lock_ids), &item.blocked_by)?;
    let follows_up_id = item
        .follows_up
        .as_deref()
        .map(|reference| {
            let task = tasks.get(reference).ok_or_else(|| {
                invalid(
                    format!("items.{idx}.follows_up"),
                    message!(messages, "core-validation-failed-goal-plan-task-in-space"),
                )
            })?;
            lock_ids.push(task.id);
            Ok::<_, GoalError>(task.id)
        })
        .transpose()?;
    Ok(CleanedItem {
        existing_task_id: None,
        title: Some(title),
        brief: Some(brief),
        blocked_by,
        follows_up_id,
        for_person_id: extras.for_person_id,
        milestone_number: extras.milestone_number,
        checks: extras.checks,
    })
}

fn clean_new_blockers(
    (tasks, links_per_task): (&HashMap<String, space_task::Model>, usize),
    (idx, lock_ids): (usize, &mut Vec<Uuid>),
    raw: &[String],
) -> Result<Vec<BlockerRef>, GoalError> {
    check_link_counts(raw, &[], links_per_task)
        .map_err(|err| invalid(format!("items.{idx}.blocked_by"), err.message()))?;
    let mut blocked_by = Vec::with_capacity(raw.len());
    for blocker in raw {
        if let Some(place) = parse_place(blocker) {
            if place > idx {
                return Err(invalid(
                    format!("items.{idx}.blocked_by"),
                    message!(
                        messages,
                        "core-validation-failed-goal-plan-blocker-place",
                        place = Value::Count(i64::try_from(place).unwrap_or(i64::MAX))
                    ),
                ));
            }
            blocked_by.push(BlockerRef::ItemIndex(place - 1));
        } else {
            let task = tasks.get(blocker.as_str()).ok_or_else(|| {
                invalid(
                    format!("items.{idx}.blocked_by"),
                    message!(messages, "core-validation-failed-other-task"),
                )
            })?;
            lock_ids.push(task.id);
            blocked_by.push(BlockerRef::Existing(task.id));
        }
    }
    Ok(blocked_by)
}

fn validate_brief_text(mut brief: String, idx: usize) -> Result<String, GoalError> {
    let field = format!("items.{idx}.brief");
    TextSanitizer::new().clean(&mut brief, &field);
    check_brief(&brief, usize::MAX).map_err(|error| invalid(field, error.message()))?;
    Ok(brief)
}

fn merge_item_checks(
    ctx: (&space_goal::Model, &Draft, &[space_goal_check::Model]),
    idx: usize,
    serves: &[String],
    verifies: &[String],
) -> Result<Vec<(Uuid, bool)>, GoalError> {
    let mut merged = BTreeMap::new();
    for id in resolve_check_list(ctx, serves, &format!("items.{idx}.serves"))? {
        merged.insert(id, false);
    }
    for id in resolve_check_list(ctx, verifies, &format!("items.{idx}.verifies"))? {
        merged.insert(id, true);
    }
    Ok(merged.into_iter().collect())
}

fn resolve_item_milestone(
    milestones: &[CleanedMilestone],
    reference: &str,
    idx: usize,
) -> Result<i64, GoalError> {
    if let Some(place) = parse_place(reference) {
        return milestones.get(place - 1).map(|m| m.number).ok_or_else(|| {
            invalid(
                format!("items.{idx}.milestone"),
                message!(
                    messages,
                    "core-validation-failed-goal-plan-milestone-place",
                    place = Value::Count(i64::try_from(place).unwrap_or(i64::MAX))
                ),
            )
        });
    }
    if let Some(number) = parse_milestone_key(reference)
        && milestones.iter().any(|m| m.number == number)
    {
        return Ok(number);
    }
    Err(invalid(
        format!("items.{idx}.milestone"),
        message!(
            messages,
            "core-validation-failed-goal-plan-milestone-missing"
        ),
    ))
}

fn parse_milestone_key(reference: &str) -> Option<i64> {
    let rest = reference.strip_prefix('M')?;
    let number = rest.parse::<i64>().ok()?;
    (number >= 1 && format!("M{number}") == reference).then_some(number)
}

fn parse_place(reference: &str) -> Option<usize> {
    let rest = reference.strip_prefix('#')?;
    let number = rest.parse::<usize>().ok()?;
    (number >= 1 && format!("#{number}") == reference).then_some(number)
}

async fn check_plan_texts(
    (tx, limits): (&DatabaseTransaction, &crate::TextSettings),
    row: &space_goal::Model,
    input: &mut NewPlanRevision,
) -> Result<(), GoalError> {
    super::input::clean_line(
        &mut input.reason,
        "reason",
        limits.reason,
        message!(messages, "core-validation-failed-goal-reason-line"),
    )?;
    let base = crate::repository::GoalPlanRepository::builder()
        .connection(tx)
        .build()
        .at_number(row.id, input.base)
        .await?;
    let milestones = match base {
        Some(base) => {
            crate::repository::GoalPlanMilestoneRepository::builder()
                .connection(tx)
                .build()
                .for_plan(base.id)
                .await?
        }
        None => Vec::new(),
    };
    for (idx, milestone) in input.milestones.iter_mut().enumerate() {
        let stored = milestone
            .key
            .as_deref()
            .and_then(parse_milestone_key)
            .and_then(|number| milestones.iter().find(|row| row.number == number))
            .map(|row| row.name.as_str());
        super::input::clean_line(
            &mut milestone.name,
            "milestones.name",
            usize::MAX,
            message!(messages, "core-validation-failed-goal-plan-milestone-name"),
        )
        .map_err(|error| remap_check_error(error, &format!("milestones.{idx}.name")))?;
        super::input::clean_changed(&mut milestone.name, "milestones.name", limits.title, stored)
            .map_err(|error| remap_check_error(error, &format!("milestones.{idx}.name")))?;
    }
    for (idx, item) in input.items.iter_mut().enumerate() {
        if let Some(title) = &mut item.title {
            super::input::clean(title, "items.title", limits.title)
                .map_err(|error| remap_check_error(error, &format!("items.{idx}.title")))?;
        }
        if let Some(brief) = &mut item.brief {
            super::input::clean(brief, "items.brief", limits.brief)
                .map_err(|error| remap_check_error(error, &format!("items.{idx}.brief")))?;
        }
    }
    Ok(())
}
