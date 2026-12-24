use std::collections::{BTreeMap, HashMap, HashSet};

use sea_orm::DatabaseTransaction;
use uuid::Uuid;

use super::change::Draft;
use super::findings::check_by_reference;
use super::input::invalid;
use super::{GoalError, NewPlanItem, NewPlanMilestone, NewPlanRevision};
use crate::domain::id::decode_task_id;
use crate::domain::key::{ItemRef, KeyKind};
use crate::domain::stored::stored_id;
use crate::domain::task_input::{TASK_REASON_MAX_CHARACTERS, validate_one_line};
use crate::domain::task_links::{BRIEF_MAX_CHARACTERS, check_link_counts};
use crate::entity::{space_goal, space_goal_check, space_task};
use crate::repository::{MemberRepository, PersonRepository, TaskRepository, unique_uuids};
use crate::{Caller, TITLE_MAX_CHARACTERS, TaskTitle, TextSanitizer};

pub(super) const MAX_PLAN_ITEMS: usize = 200;
pub(super) const MAX_PLAN_MILESTONES: usize = 50;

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
    tx: &DatabaseTransaction,
    caller: &Caller,
    row: &space_goal::Model,
    (draft, identities, used_milestones): (&Draft, &[space_goal_check::Model], &[i64]),
    input: NewPlanRevision,
) -> Result<CleanedPlanRevision, GoalError> {
    let reason = clean_reason(input.reason)?;
    if input.round_cap.is_some_and(|cap| cap < 1) {
        return Err(invalid("round_cap", "Give a round cap of 1 or more."));
    }
    if input.milestones.len() > MAX_PLAN_MILESTONES {
        return Err(invalid(
            "milestones",
            format!("Give at most {MAX_PLAN_MILESTONES} milestones."),
        ));
    }
    if input.items.len() > MAX_PLAN_ITEMS {
        return Err(invalid(
            "items",
            format!("Give at most {MAX_PLAN_ITEMS} items."),
        ));
    }
    let milestones = clean_milestones((row, draft, identities), used_milestones, input.milestones)?;
    let (tasks, people) = resolve_references(tx, caller, row, &input.items).await?;
    let (items, lock_task_ids) = clean_items(
        (row, draft, identities),
        (&milestones, &tasks, &people),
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

fn clean_reason(mut reason: String) -> Result<String, GoalError> {
    if reason.contains('\0') {
        return Err(invalid("reason", "Must not contain NUL bytes."));
    }
    TextSanitizer::new().clean(&mut reason, "reason");
    validate_one_line(&reason, TASK_REASON_MAX_CHARACTERS)
        .map_err(|_| invalid("reason", "Give a one-line reason."))?;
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
                            "Give a milestone key of this goal, or omit key for a new one.",
                        )
                    })?;
                if !seen.insert(parsed) {
                    return Err(invalid(
                        format!("milestones.{idx}.key"),
                        format!("Milestone {key} appears more than once."),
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
                "Must not contain NUL bytes.",
            ));
        }
        TextSanitizer::new().clean(&mut name, &format!("milestones.{idx}.name"));
        validate_one_line(&name, TITLE_MAX_CHARACTERS).map_err(|_| {
            invalid(
                format!("milestones.{idx}.name"),
                "Give a one-line milestone name.",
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
    tx: &DatabaseTransaction,
    caller: &Caller,
    row: &space_goal::Model,
    items: &[NewPlanItem],
) -> Result<(HashMap<String, space_task::Model>, HashMap<String, Uuid>), GoalError> {
    let task_refs = collect_task_refs(items);
    let tasks = resolve_space_tasks(tx, row.space_id, &task_refs).await?;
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

async fn resolve_space_tasks(
    tx: &DatabaseTransaction,
    space_id: Uuid,
    references: &[String],
) -> Result<HashMap<String, space_task::Model>, GoalError> {
    if references.is_empty() {
        return Ok(HashMap::new());
    }
    let parsed: Vec<_> = references
        .iter()
        .map(|reference| ItemRef::parse(KeyKind::Task, reference))
        .collect();
    let random_ids = unique_uuids(
        &parsed
            .iter()
            .filter_map(|reference| match reference {
                ItemRef::Id(id) => decode_task_id(id),
                ItemRef::Key(_) => None,
            })
            .collect::<Vec<_>>(),
    );
    let mut numbers: Vec<_> = parsed
        .iter()
        .filter_map(|reference| match reference {
            ItemRef::Id(_) => None,
            ItemRef::Key(number) => Some(*number),
        })
        .collect();
    numbers.sort_unstable();
    numbers.dedup();
    let space = space_id.to_string();
    let repo = TaskRepository::builder().connection(tx).build();
    let mut rows = repo.by_random_ids(&space, &random_ids).await?;
    rows.extend(repo.by_numbers(&space, &numbers).await?);
    let mut map = HashMap::new();
    for (reference, item_ref) in references.iter().zip(parsed) {
        if let Some(task) = rows.iter().find(|task| match item_ref {
            ItemRef::Id(id) => decode_task_id(id) == Some(task.random_id),
            ItemRef::Key(number) => number == task.number,
        }) {
            map.insert(reference.clone(), task.clone());
        }
    }
    Ok(map)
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
        if stored_id(reference).is_some() {
            id_strings.push(reference.clone());
        } else if !reference.trim().is_empty() {
            usernames.push(reference.clone());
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
    (milestones, tasks, people): (
        &[CleanedMilestone],
        &HashMap<String, space_task::Model>,
        &HashMap<String, Uuid>,
    ),
    items: Vec<NewPlanItem>,
) -> Result<(Vec<CleanedItem>, Vec<Uuid>), GoalError> {
    let mut seen_tasks = HashSet::new();
    let mut lock_ids = Vec::new();
    let mut cleaned = Vec::with_capacity(items.len());
    for (idx, item) in items.into_iter().enumerate() {
        let item = clean_one_item(
            (row, draft, identities),
            (milestones, tasks, people),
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
    (milestones, tasks, people): (
        &[CleanedMilestone],
        &HashMap<String, space_task::Model>,
        &HashMap<String, Uuid>,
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
                    "Name an active person in this space.",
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
    clean_new_item(tasks, (idx, lock_ids), (item, extras))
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
                "Name a task filed under this goal.",
            )
        })?;
    if !seen_tasks.insert(task.id) {
        return Err(invalid(
            format!("items.{idx}.task"),
            "Name each task at most once in a plan.",
        ));
    }
    if item.title.is_some() {
        return Err(invalid(
            format!("items.{idx}.title"),
            "An existing task keeps its title.",
        ));
    }
    if !item.blocked_by.is_empty() {
        return Err(invalid(
            format!("items.{idx}.blocked_by"),
            "An existing task keeps its blockers.",
        ));
    }
    if item.follows_up.is_some() {
        return Err(invalid(
            format!("items.{idx}.follows_up"),
            "An existing task keeps its origin.",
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
    tasks: &HashMap<String, space_task::Model>,
    (idx, lock_ids): (usize, &mut Vec<Uuid>),
    (item, extras): (NewPlanItem, CleanedItemExtras),
) -> Result<CleanedItem, GoalError> {
    let mut title = item
        .title
        .ok_or_else(|| invalid(format!("items.{idx}.title"), "Give a task title."))?;
    TextSanitizer::new().clean(&mut title, &format!("items.{idx}.title"));
    let title = TaskTitle::try_from(title)
        .map_err(|err| invalid(format!("items.{idx}.title"), err.to_string()))?;
    let raw_brief = item
        .brief
        .ok_or_else(|| invalid(format!("items.{idx}.brief"), "Give a brief."))?;
    let brief = validate_brief_text(raw_brief, idx)?;
    check_link_counts(&item.blocked_by, &[])
        .map_err(|err| invalid(format!("items.{idx}.blocked_by"), err.to_string()))?;
    let mut blocked_by = Vec::with_capacity(item.blocked_by.len());
    for blocker in &item.blocked_by {
        if let Some(place) = parse_place(blocker) {
            if place > idx {
                return Err(invalid(
                    format!("items.{idx}.blocked_by"),
                    format!("Place #{place} must name an earlier item in this plan."),
                ));
            }
            blocked_by.push(BlockerRef::ItemIndex(place - 1));
        } else {
            let task = tasks.get(blocker.as_str()).ok_or_else(|| {
                invalid(
                    format!("items.{idx}.blocked_by"),
                    "Name another task in this space.",
                )
            })?;
            lock_ids.push(task.id);
            blocked_by.push(BlockerRef::Existing(task.id));
        }
    }
    let follows_up_id = item
        .follows_up
        .as_deref()
        .map(|reference| {
            let task = tasks.get(reference).ok_or_else(|| {
                invalid(
                    format!("items.{idx}.follows_up"),
                    "Name a task in this space.",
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

fn validate_brief_text(mut brief: String, idx: usize) -> Result<String, GoalError> {
    if brief.contains('\0') {
        return Err(invalid(
            format!("items.{idx}.brief"),
            "Must not contain NUL bytes.",
        ));
    }
    TextSanitizer::new().clean(&mut brief, &format!("items.{idx}.brief"));
    validate_one_line(&brief, BRIEF_MAX_CHARACTERS).map_err(|_| {
        let count = brief.chars().count();
        if count > BRIEF_MAX_CHARACTERS {
            invalid(
                format!("items.{idx}.brief"),
                format!("The brief is {count} characters; the limit is {BRIEF_MAX_CHARACTERS}."),
            )
        } else {
            invalid(format!("items.{idx}.brief"), "Give a one-line brief.")
        }
    })?;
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
                format!("Place #{place} does not name a milestone in this revision."),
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
        "Name a milestone in this revision.",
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
