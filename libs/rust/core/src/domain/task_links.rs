//! A planned task's brief, the tasks it is blocked by and the Knowledge it links.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::slice::from_ref;
use std::time::Duration;

use chrono::{DateTime, Utc};
use lorebay_messages::{Value, message};
use lorebay_types::{Reference, Secret, is_id_shaped};
use sea_orm::{ActiveModelTrait, DatabaseTransaction, DbErr, IntoActiveModel, Set};
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_names::{agent_name, agent_names_for_reader};
use super::id::{decode_task_id, encode_task_id};
use super::key::{ItemRef, KeyKind, format_key};
use super::knowledge::readable_entries;
use super::live::readable_live_tasks;
use super::request_arrivals::NewArrival;
use super::space_access::{SpaceAccessError, tenant_space};
use super::stored::{require_stored_id, stored_time};
use super::task_access::{TaskAccessError, TaskAction, check_task};
use super::task_input::validate_one_line;
use super::{
    AgentMark, KnowledgeTarget, Task, TaskError, TaskFlag, TaskFlagKind, TaskState, TaskTarget,
    TaskWaitingPerson, TaskWrite,
};
use crate::entity::{space_task as task, space_task_blocker as blocker, space_task_knowledge};
use crate::repository::{
    GoalPursuitRepository, KnowledgeRepository, TaskBlockerRepository, TaskKnowledgeRepository,
    TaskRepository,
};
use crate::{Caller, LibraryState, TextSanitizer, Write, WriteOperation, messages};

// The task contract names a person at most 100 sub-tasks, so another number would break it.
pub(crate) const PERSON_SUBTASKS_MAX: usize = 100;

/// A task on either end of a block, or a sub-task.
#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TaskLink {
    pub task_id: Secret<String>,
    pub key: String,
    pub short_link: Option<String>,
    pub title: String,
    pub state: TaskState,
    /// Whether the linked task is working without recent writes.
    #[builder(default = false)]
    #[serde(skip)]
    pub quiet: bool,
    /// A blocker's holder or else planner; a sub-task's current or last holder, none while Planned.
    pub agent_name: Option<String>,
    /// The ID of the agent `agent_name` names.
    #[serde(skip)]
    pub agent_id: Option<String>,
    #[builder(default = None)]
    #[serde(skip)]
    pub agent_mark: Option<Box<AgentMark>>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TaskKnowledgeLink {
    pub id: String,
    /// The entry's current path.
    pub path: String,
    pub short_link: Option<String>,
    pub removed: bool,
}

/// One task's links, holding only what its reader can read.
#[derive(Clone, Debug, Default)]
pub(super) struct TaskLinks {
    blocked_by: Vec<TaskLink>,
    blocks: Vec<TaskLink>,
    knowledge: Vec<TaskKnowledgeLink>,
}

impl TaskLinks {
    pub(super) fn apply(self, task: &mut Task) {
        if matches!(
            task.state,
            TaskState::Planned | TaskState::Working | TaskState::Waiting
        ) {
            task.flags.extend(
                self.blocked_by
                    .iter()
                    .filter_map(|link| block_flag(&link.key, link.state)),
            );
        }
        task.blocked_by = self.blocked_by;
        task.blocks = self.blocks;
        task.knowledge = self.knowledge;
    }
}

/// Input for taking one canceled blocker out of a task's `blocked_by` list.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RemoveTaskBlockerInput {
    pub blocker: String,
}

/// A canceled blocker removed from a task, with who removed it and when.
#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RemovedBlocker {
    pub task: TaskLink,
    pub by: TaskWaitingPerson,
    pub at: i64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct StoredRemovedBlocker {
    blocker_id: Uuid,
    person_id: Uuid,
    at: i64,
}

/// Takes one canceled blocker out of `target`'s `blocked_by` list at once.
pub async fn remove_task_blocker(
    write: &mut Write<'_>,
    caller: &Caller,
    target: TaskTarget<'_>,
    input: RemoveTaskBlockerInput,
) -> Result<TaskWrite, TaskError> {
    caller.person()?;
    write
        .begin_operation(caller, WriteOperation::RemoveTaskBlocker, target.into())
        .await??;
    let row = check_task(
        write.access(),
        caller,
        target.check(TaskAction::RemoveBlocker),
    )
    .await?;
    let (blocker, links) = resolve_removable_blocker(write, caller, &row, &input.blocker).await?;
    let removed = TaskBlockerRepository::builder()
        .connection(write.transaction())
        .tenant_id(row.tenant_id)
        .build()
        .delete_link(row.id, blocker.id)
        .await?;
    if !removed {
        return Err(TaskAccessError::StateInvalid(row.state.clone()).into());
    }
    let now = write.now_millis()?;
    let person_id = require_stored_id(&caller.person_id)?;
    let row = append_removed_blocker(write, row, (blocker.id, person_id, now)).await?;
    record_removed_blocker_effects(write, caller, (&row, &blocker, &links), (person_id, now))
        .await?;
    super::tasks::task_write_response(write, caller, row, Vec::new()).await
}

type Reader<'a> = (&'a LibraryState, Option<&'a Caller>);

pub(super) fn stored_removed_blocker_person_ids(
    value: Option<&serde_json::Value>,
) -> Result<Vec<String>, TaskError> {
    Ok(parse_removed_blockers(value)?
        .into_iter()
        .map(|entry| entry.person_id.to_string())
        .collect())
}

pub(super) async fn add_task_links(
    (state, caller): (&LibraryState, &Caller),
    tx: &DatabaseTransaction,
    (id, raw_blockers_removed, task): (Uuid, Option<&serde_json::Value>, &mut Task),
    people: (&HashMap<String, String>, &HashSet<String>),
    timing: (DateTime<Utc>, Duration),
) -> Result<(), TaskError> {
    let tenant = require_stored_id(&caller.tenant_id)?;
    let reader = (state, Some(caller));
    if let Some(links) = Box::pin(load_task_links(reader, tx, (tenant, &[id]), timing))
        .await?
        .remove(&id)
    {
        links.apply(task);
    }
    add_removed_blockers(
        (state, caller),
        tx,
        (raw_blockers_removed, task),
        people,
        timing,
    )
    .await?;
    add_subtasks((state, caller), tx, (id, task), timing).await
}

async fn add_removed_blockers(
    (state, caller): (&LibraryState, &Caller),
    tx: &DatabaseTransaction,
    (raw, task): (Option<&serde_json::Value>, &mut Task),
    (names, former): (&HashMap<String, String>, &HashSet<String>),
    timing: (DateTime<Utc>, Duration),
) -> Result<(), TaskError> {
    let stored = parse_removed_blockers(raw)?;
    if stored.is_empty() {
        return Ok(());
    }
    let ids: Vec<_> = stored
        .iter()
        .map(|entry| entry.blocker_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let references = Box::pin(linked_tasks(
        (state, Some(caller)),
        tx,
        &ids,
        timing,
        holder_or_planner,
    ))
    .await?;
    task.blockers_removed = stored
        .into_iter()
        .filter_map(|entry| {
            let (_, link) = references.get(&entry.blocker_id)?;
            let person_id = entry.person_id.to_string();
            let name = names
                .get(&person_id)
                .cloned()
                .unwrap_or_else(|| "a former member".to_owned());
            Some(RemovedBlocker {
                task: link.clone(),
                by: TaskWaitingPerson {
                    id: person_id.clone(),
                    name,
                    former: former.contains(&person_id) || !names.contains_key(&person_id),
                },
                at: entry.at,
            })
        })
        .collect();
    Ok(())
}

fn parse_removed_blockers(
    value: Option<&serde_json::Value>,
) -> Result<Vec<StoredRemovedBlocker>, TaskError> {
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    serde_json::from_value(value.clone())
        .map_err(|error| DbErr::Type(format!("Invalid blockers_removed: {error}")).into())
}

async fn resolve_removable_blocker(
    write: &Write<'_>,
    caller: &Caller,
    row: &task::Model,
    reference: &str,
) -> Result<(task::Model, Vec<blocker::Model>), TaskError> {
    let tx = write.transaction();
    let blocker = tasks_by_reference(tx, &row.space_id.to_string(), &[reference.to_owned()])
        .await?
        .into_iter()
        .next()
        .flatten()
        .ok_or(TaskError::NotFound)?;
    let readable = readable_live_tasks(write.state(), tx, Some(caller), from_ref(&blocker)).await?;
    if !readable.contains(&blocker.id) {
        return Err(TaskError::NotFound);
    }
    let links = TaskBlockerRepository::builder()
        .connection(tx)
        .tenant_id(row.tenant_id)
        .build()
        .blocking(&[row.id])
        .await?;
    if blocker.state != "canceled" || !links.iter().any(|link| link.blocked_by_id == blocker.id) {
        return Err(TaskAccessError::StateInvalid(row.state.clone()).into());
    }
    Ok((blocker, links))
}

async fn append_removed_blocker(
    write: &Write<'_>,
    row: task::Model,
    (blocker_id, person_id, at): (Uuid, Uuid, i64),
) -> Result<task::Model, TaskError> {
    let mut list = parse_removed_blockers(row.blockers_removed.as_ref())?;
    list.push(StoredRemovedBlocker {
        blocker_id,
        person_id,
        at,
    });
    let value = serde_json::to_value(list).map_err(anyhow::Error::from)?;
    let mut active = row.into_active_model();
    active.blockers_removed = Set(Some(value));
    Ok(active.update(write.transaction()).await?)
}

async fn record_removed_blocker_effects(
    write: &mut Write<'_>,
    caller: &Caller,
    (row, blocker, links): (&task::Model, &task::Model, &[blocker::Model]),
    (person_id, now): (Uuid, i64),
) -> Result<(), TaskError> {
    let remaining: Vec<_> = links
        .iter()
        .map(|link| link.blocked_by_id)
        .filter(|id| *id != blocker.id)
        .collect();
    let still_canceled = !remaining.is_empty()
        && TaskRepository::builder()
            .connection(write.transaction())
            .build()
            .by_ids(&remaining)
            .await?
            .iter()
            .any(|task| task.state == "canceled");
    if !still_canceled {
        let after = super::task_leases::current_flags(write, row, now).await?;
        let mut before = after.clone();
        before.push(TaskFlag {
            kind: TaskFlagKind::UpstreamCanceled,
            words: String::new(),
        });
        super::task_leases::record_flag_change(
            write,
            &caller.tenant_id,
            row,
            (&before, &after),
            stored_time(now)?.to_utc(),
        )?;
    }
    super::task_leases::task_event(
        write,
        &caller.tenant_id,
        row,
        (crate::TASK_BLOCKER_REMOVED, &row.state),
        now,
    )?;
    if let Some(agent) = current_planner_agent(write.transaction(), row).await? {
        write.queue_arrival(
            row.tenant_id,
            NewArrival::blocker_removed(
                (row.space_id, agent),
                row.id,
                blocker.id,
                person_id,
                stored_time(now)?,
            ),
        );
    }
    Ok(())
}

async fn current_planner_agent(
    tx: &DatabaseTransaction,
    row: &task::Model,
) -> Result<Option<Uuid>, DbErr> {
    let pursuer = if let Some(goal_id) = row.goal_id {
        GoalPursuitRepository::builder()
            .connection(tx)
            .build()
            .latest_for(&[goal_id])
            .await?
            .into_iter()
            .find(|pursuit| pursuit.ended_at.is_none())
            .map(|pursuit| pursuit.agent_id)
    } else {
        None
    };
    Ok(pursuer.or(row.planner_agent_id))
}

async fn add_subtasks(
    (state, caller): (&LibraryState, &Caller),
    tx: &DatabaseTransaction,
    (id, task): (Uuid, &mut Task),
    timing: (DateTime<Utc>, Duration),
) -> Result<(), TaskError> {
    let ids = TaskRepository::builder()
        .connection(tx)
        .build()
        .child_ids(id)
        .await?;
    let reader = (state, Some(caller));
    let mut children: Vec<_> = Box::pin(linked_tasks(reader, tx, &ids, timing, holder))
        .await?
        .into_values()
        .collect();
    // Open ones come first, so ended work never crowds them out of a short list.
    children.sort_by_key(|(number, link)| (!link.state.is_open(), *number));
    let named = if caller.is_agent() {
        state.settings().core.subtasks_named.get()
    } else {
        PERSON_SUBTASKS_MAX
    };
    let more = children.len().saturating_sub(named);
    task.more_subtasks = (more > 0).then(|| format!("and {} more", super::format_count(more)));
    task.subtasks = children
        .into_iter()
        .take(named)
        .map(|(_, link)| link)
        .collect();
    Ok(())
}

pub(super) async fn load_task_links(
    (state, caller): Reader<'_>,
    tx: &DatabaseTransaction,
    (tenant, ids): (Uuid, &[Uuid]),
    (db_now, lease): (DateTime<Utc>, Duration),
) -> Result<HashMap<Uuid, TaskLinks>, TaskError> {
    let repository = TaskBlockerRepository::builder()
        .connection(tx)
        .tenant_id(tenant)
        .build();
    // Boxed awaits keep a debug build's frames small enough for a 2 MiB stack.
    let blockers = Box::pin(repository.blocking(ids)).await?;
    let blocked = Box::pin(repository.blocked_by(ids)).await?;
    let linked: Vec<_> = blockers
        .iter()
        .map(|row| row.blocked_by_id)
        .chain(blocked.iter().map(|row| row.task_id))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let timing = (db_now, lease);
    let references = Box::pin(linked_tasks(
        (state, caller),
        tx,
        &linked,
        timing,
        holder_or_planner,
    ))
    .await?;
    let mut links: HashMap<Uuid, TaskLinks> = HashMap::new();
    for (link, owner) in ordered(&references, &blockers, |row| {
        (row.blocked_by_id, row.task_id)
    }) {
        links.entry(owner).or_default().blocked_by.push(link);
    }
    let mut blocked = blocked;
    blocked.retain(|row| references.contains_key(&row.task_id));
    blocked.sort_by_key(|row| row.task_id);
    let mut kept: HashMap<Uuid, usize> = HashMap::new();
    blocked.retain(|row| {
        let count = kept.entry(row.blocked_by_id).or_default();
        *count += 1;
        *count <= state.settings().core.tasks.links_per_task
    });
    for row in &blocked {
        if let Some((_, link)) = references.get(&row.task_id) {
            let entry = links.entry(row.blocked_by_id).or_default();
            entry.blocks.push(link.clone());
        }
    }
    for (task, link) in Box::pin(knowledge_links((state, caller), tx, (tenant, ids))).await? {
        links.entry(task).or_default().knowledge.push(link);
    }
    Ok(links)
}

/// The `blocked` flags of a list page's open tasks, in one read.
pub(super) async fn blocked_flags(
    (state, caller): Reader<'_>,
    tx: &DatabaseTransaction,
    tasks: &[task::Model],
) -> Result<HashMap<Uuid, Vec<TaskFlag>>, TaskError> {
    let open: Vec<_> = tasks
        .iter()
        .filter(|row| matches!(row.state.as_str(), "planned" | "working" | "waiting"))
        .map(|row| row.id)
        .collect();
    let Some(tenant) = tasks.first().map(|row| row.tenant_id) else {
        return Ok(HashMap::new());
    };
    // A canceled blocker's flag shows only on reads of the task itself.
    let (links, mut blockers) = open_blockers(tx, tenant, &open).await?;
    if links.is_empty() {
        return Ok(HashMap::new());
    }
    let readable = readable_live_tasks(state, tx, caller, &blockers).await?;
    blockers.retain(|row| readable.contains(&row.id));
    blockers.sort_by_key(|row| row.number);
    let mut flags: HashMap<Uuid, Vec<TaskFlag>> = HashMap::new();
    for row in blockers {
        let state = TaskState::try_from(row.state.as_str())
            .map_err(|_| anyhow::anyhow!("Invalid task state"))?;
        let Some(flag) = block_flag(&format_key(KeyKind::Task, row.number), state) else {
            continue;
        };
        for link in links.iter().filter(|link| link.blocked_by_id == row.id) {
            flags.entry(link.task_id).or_default().push(flag.clone());
        }
    }
    Ok(flags)
}

/// The blocker links of `tasks`, and those of the linked blockers that are neither done nor canceled.
pub(super) async fn open_blockers(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    tasks: &[Uuid],
) -> Result<(Vec<blocker::Model>, Vec<task::Model>), DbErr> {
    let links = TaskBlockerRepository::builder()
        .connection(tx)
        .tenant_id(tenant)
        .build()
        .blocking(tasks)
        .await?;
    let ids: Vec<_> = links.iter().map(|row| row.blocked_by_id).collect();
    let mut blockers = TaskRepository::builder()
        .connection(tx)
        .build()
        .by_ids(&ids)
        .await?;
    blockers.retain(|row| !matches!(row.state.as_str(), "done" | "canceled"));
    Ok((links, blockers))
}

/// Refuses more links than one plan may name, before any is looked up.
pub(in crate::domain) fn check_link_counts(
    blocked_by: &[String],
    knowledge: &[String],
    most: usize,
) -> Result<(), TaskError> {
    for (field, given, kind) in [
        ("blocked_by", blocked_by, "tasks"),
        ("knowledge", knowledge, "entries"),
    ] {
        if given.len() > most {
            return Err(TaskError::Validation {
                field,
                code: "too_long",
                detail: message!(
                    messages,
                    "core-validation-failed-too-many-links",
                    max = Value::Count(most as i64),
                    kind = Value::Text(kind.to_owned())
                ),
            });
        }
    }
    Ok(())
}

pub(super) fn clean_brief(
    mut brief: String,
    number: i64,
    sanitizer: &mut TextSanitizer,
    limit: usize,
) -> Result<String, TaskError> {
    sanitizer.clean(
        &mut brief,
        &format!("{}'s brief", format_key(KeyKind::Task, number)),
    );
    check_brief(&brief, limit)?;
    Ok(brief)
}

/// Refuses a brief that isn't one line within its limit.
pub(in crate::domain) fn check_brief(brief: &str, limit: usize) -> Result<(), TaskError> {
    let actual = brief.chars().count();
    if actual > limit {
        return Err(TaskError::Validation {
            field: "brief",
            code: "too_long",
            detail: message!(
                messages,
                "core-validation-failed-brief-too-long",
                actual = Value::Number(i64::try_from(actual).unwrap_or(i64::MAX)),
                limit = Value::Number(i64::try_from(limit).unwrap_or(i64::MAX))
            ),
        });
    }
    validate_one_line(brief, limit).map_err(|error| TaskError::Text {
        field: "brief",
        error,
    })
}

/// The row each reference names in this space, or `None`; refusing waits until the rows are locked.
pub(super) async fn resolve_blockers(
    tx: &DatabaseTransaction,
    caller: &Caller,
    space: &str,
    references: &[String],
) -> Result<Vec<Option<Uuid>>, TaskError> {
    if references.is_empty() {
        return Ok(Vec::new());
    }
    let space = match tenant_space(tx, caller, space).await {
        Ok((space, _)) => space.id.to_string(),
        // The parent check that follows refuses an unknown space.
        Err(SpaceAccessError::NotFound) => return Ok(Vec::new()),
        Err(error) => return Err(error.into()),
    };
    let rows = tasks_by_reference(tx, &space, references).await?;
    Ok(rows.into_iter().map(|row| row.map(|row| row.id)).collect())
}

/// The task each reference names in this space, in order, or `None`.
pub(in crate::domain) async fn tasks_by_reference(
    tx: &DatabaseTransaction,
    space: &str,
    references: &[String],
) -> Result<Vec<Option<task::Model>>, DbErr> {
    if references.is_empty() {
        return Ok(Vec::new());
    }
    let references: Vec<_> = references
        .iter()
        .map(|reference| ItemRef::parse(KeyKind::Task, reference))
        .collect();
    let random_ids: Vec<_> = references
        .iter()
        .filter_map(|reference| match reference {
            ItemRef::Id(id) => decode_task_id(id),
            ItemRef::Key(_) => None,
        })
        .collect();
    let numbers: Vec<_> = references
        .iter()
        .filter_map(|reference| match reference {
            ItemRef::Id(_) => None,
            ItemRef::Key(number) => Some(*number),
        })
        .collect();
    let repository = TaskRepository::builder().connection(tx).build();
    let mut rows = repository.by_random_ids(space, &random_ids).await?;
    rows.extend(repository.by_numbers(space, &numbers).await?);
    Ok(references
        .into_iter()
        .map(|reference| {
            rows.iter()
                .find(|row| match reference {
                    ItemRef::Id(id) => decode_task_id(id) == Some(row.random_id),
                    ItemRef::Key(number) => number == row.number,
                })
                .cloned()
        })
        .collect())
}

/// The blockers' rows and the entries' IDs, or the refusal naming the argument.
pub(super) async fn checked_links(
    reader: (&LibraryState, &Caller),
    tx: &DatabaseTransaction,
    space_id: Uuid,
    (blockers, paths): (&[Option<Uuid>], &[String]),
) -> Result<(Vec<task::Model>, Vec<Uuid>), TaskError> {
    let blockers = Box::pin(checked_blockers(reader, tx, space_id, blockers)).await?;
    let entries = Box::pin(checked_knowledge(reader, tx, space_id, paths)).await?;
    if !entries.is_empty() {
        // Entry before space is the lock order, and a proposal holds the entry to take a number.
        let locked = Box::pin(
            KnowledgeRepository::builder()
                .connection(tx)
                .build()
                .lock_key_share_ids(require_stored_id(&reader.1.tenant_id)?, &entries),
        )
        .await?;
        if locked != entries.len() {
            return Err(knowledge_refusal());
        }
    }
    Ok((blockers, entries))
}

pub(super) async fn insert_links(
    write: &mut Write<'_>,
    task: &task::Model,
    (blockers, entries): (&[task::Model], &[Uuid]),
) -> Result<(), TaskError> {
    let links: Vec<_> = blockers.iter().map(|blocker| (task, blocker)).collect();
    Box::pin(insert_blockers(write, &links)).await?;
    let tx = write.transaction();
    Box::pin(
        TaskKnowledgeRepository::builder()
            .connection(tx)
            .tenant_id(task.tenant_id)
            .build()
            .insert_many(
                (0_i64..)
                    .zip(entries)
                    .map(|(position, id)| space_task_knowledge::ActiveModel {
                        tenant_id: Set(task.tenant_id),
                        space_id: Set(task.space_id),
                        task_id: Set(task.id),
                        knowledge_id: Set(*id),
                        position: Set(position),
                        created_at: Set(task.created_at),
                    })
                    .collect(),
            ),
    )
    .await?;
    Ok(())
}

/// Links each blocked task to one blocking it, both of one space.
pub(super) async fn insert_blockers(
    write: &mut Write<'_>,
    links: &[(&task::Model, &task::Model)],
) -> Result<(), TaskError> {
    let Some((first, _)) = links.first() else {
        return Ok(());
    };
    let rows = links
        .iter()
        .map(|(task, by)| blocker::ActiveModel {
            tenant_id: Set(task.tenant_id),
            space_id: Set(task.space_id),
            task_id: Set(task.id),
            blocked_by_id: Set(by.id),
            created_at: Set(task.created_at),
        })
        .collect();
    Box::pin(
        TaskBlockerRepository::builder()
            .connection(write.transaction())
            .tenant_id(first.tenant_id)
            .build()
            .insert_many(rows),
    )
    .await?;
    // The create answer carries no flags, so the planner hears of a canceled blocker.
    let canceled: Vec<_> = links
        .iter()
        .filter(|(_, by)| by.state == "canceled")
        .map(|&(task, by)| (task, by.id))
        .collect();
    Box::pin(queue_new_plan_notices(
        write,
        &first.tenant_id.to_string(),
        &canceled,
        &[],
    ))
    .await?;
    Ok(())
}

/// Tells the planner of every open task blocked by one of the just canceled tasks.
/// Skips a task whose planner is the same agent already told of its canceled parent.
pub(super) async fn queue_upstream_canceled(
    write: &mut Write<'_>,
    tenant: &str,
    canceled: &[Uuid],
    told: &[(Uuid, Uuid)],
) -> anyhow::Result<()> {
    let tx = write.transaction();
    let links = TaskBlockerRepository::builder()
        .connection(tx)
        .tenant_id(require_stored_id(tenant)?)
        .build()
        .blocked_by(canceled)
        .await?;
    if links.is_empty() {
        return Ok(());
    }
    let ids: Vec<_> = links.iter().map(|row| row.task_id).collect();
    let tasks: HashMap<_, _> = TaskRepository::builder()
        .connection(tx)
        .build()
        .by_ids(&ids)
        .await?
        .into_iter()
        .filter(|row| matches!(row.state.as_str(), "planned" | "working" | "waiting"))
        .map(|row| (row.id, row))
        .collect();
    let blocked: Vec<_> = links
        .iter()
        .filter_map(|link| Some((tasks.get(&link.task_id)?, link.blocked_by_id)))
        .collect();
    queue_new_plan_notices(write, tenant, &blocked, told).await
}

fn block_flag(key: &str, state: TaskState) -> Option<TaskFlag> {
    let (kind, suffix) = match state {
        TaskState::Done => return None,
        TaskState::Canceled => (TaskFlagKind::UpstreamCanceled, " · canceled"),
        TaskState::Failed => (TaskFlagKind::Blocked, " · failed"),
        TaskState::Planned | TaskState::Working | TaskState::Waiting => (TaskFlagKind::Blocked, ""),
    };
    Some(TaskFlag {
        kind,
        words: format!("Blocked by {key}{suffix}"),
    })
}

/// Pairs each row's linked task with the task it belongs to, by task number.
fn ordered(
    references: &HashMap<Uuid, (i64, TaskLink)>,
    rows: &[blocker::Model],
    ends: impl Fn(&blocker::Model) -> (Uuid, Uuid),
) -> Vec<(TaskLink, Uuid)> {
    let mut links: Vec<_> = rows
        .iter()
        .filter_map(|row| {
            let (linked, owner) = ends(row);
            let (number, link) = references.get(&linked)?;
            Some((*number, link.clone(), owner))
        })
        .collect();
    links.sort_by_key(|(number, ..)| *number);
    links
        .into_iter()
        .map(|(_, link, owner)| (link, owner))
        .collect()
}

async fn linked_tasks(
    (state, caller): Reader<'_>,
    tx: &DatabaseTransaction,
    ids: &[Uuid],
    (db_now, lease): (DateTime<Utc>, Duration),
    named: fn(&task::Model) -> Option<Uuid>,
) -> Result<HashMap<Uuid, (i64, TaskLink)>, TaskError> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    // Waiting is derived from open requests, so a stored state can't be shown.
    let snapshot = Box::pin(super::task_snapshot::for_tasks(tx, ids, db_now, lease)).await?;
    let rows = Box::pin(
        TaskRepository::builder()
            .connection(tx)
            .snapshot(Some(snapshot))
            .build()
            .by_ids(ids),
    )
    .await?;
    let readable = Box::pin(readable_live_tasks(state, tx, caller, &rows)).await?;
    let spaces: Vec<_> = rows
        .iter()
        .map(|row| row.space_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let names = Box::pin(agent_names_for_reader(tx, &spaces, caller)).await?;
    rows.into_iter()
        .filter(|row| readable.contains(&row.id))
        .map(|row| {
            let agent = named(&row);
            let link = TaskLink::builder()
                .task_id(encode_task_id(row.random_id))
                .key(format_key(KeyKind::Task, row.number))
                .short_link(super::short_links::short_link(
                    state.settings(),
                    super::short_links::LinkKind::Task,
                    &row.link_token,
                ))
                .title(row.title)
                .state(
                    TaskState::try_from(row.state.as_str())
                        .map_err(|_| anyhow::anyhow!("Invalid task state"))?,
                )
                .quiet(row.state == "working" && row.quiet)
                .agent_name(agent.map(|id| agent_name(&names, id)).transpose()?)
                .agent_id(agent.map(|id| id.to_string()))
                .build();
            Ok((row.id, (row.number, link)))
        })
        .collect()
}

/// Who has a sub-task: nobody while it is Planned, even if an agent held it before.
fn holder(row: &task::Model) -> Option<Uuid> {
    row.agent_id.filter(|_| row.state != "planned")
}

fn holder_or_planner(row: &task::Model) -> Option<Uuid> {
    row.holder.or(row.planner_agent_id)
}

async fn knowledge_links(
    (state, caller): Reader<'_>,
    tx: &DatabaseTransaction,
    (tenant, ids): (Uuid, &[Uuid]),
) -> Result<Vec<(Uuid, TaskKnowledgeLink)>, TaskError> {
    let rows = Box::pin(
        TaskKnowledgeRepository::builder()
            .connection(tx)
            .tenant_id(tenant)
            .build()
            .for_tasks(ids),
    )
    .await?;
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let entry_ids: Vec<_> = rows
        .iter()
        .map(|row| row.knowledge_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let entries = Box::pin(
        KnowledgeRepository::builder()
            .connection(tx)
            .build()
            .by_ids(&entry_ids),
    )
    .await?;
    let entries: HashMap<_, _> = Box::pin(readable_entries(state, tx, caller, entries))
        .await?
        .into_iter()
        .map(|entry| (entry.id, entry))
        .collect();
    Ok(rows
        .into_iter()
        .filter_map(|row| {
            let entry = entries.get(&row.knowledge_id)?;
            let removed = entry.deleted_at.is_some();
            let link = TaskKnowledgeLink {
                id: entry.id.to_string(),
                path: entry.path.clone(),
                short_link: (!removed)
                    .then(|| {
                        super::short_links::short_link(
                            state.settings(),
                            super::short_links::LinkKind::Knowledge,
                            &entry.link_token,
                        )
                    })
                    .flatten(),
                removed,
            };
            Some((row.task_id, link))
        })
        .collect())
}

/// Reads the locked blockers, refusing one that is missing, elsewhere or unreadable alike.
async fn checked_blockers(
    (state, caller): (&LibraryState, &Caller),
    tx: &DatabaseTransaction,
    space: Uuid,
    resolved: &[Option<Uuid>],
) -> Result<Vec<task::Model>, TaskError> {
    let ids: Vec<_> = resolved.iter().flatten().copied().collect();
    let rows = Box::pin(
        TaskRepository::builder()
            .connection(tx)
            .build()
            .by_ids(&ids),
    )
    .await?;
    let readable = Box::pin(readable_live_tasks(state, tx, Some(caller), &rows)).await?;
    let found: HashSet<_> = rows
        .iter()
        .filter(|row| row.space_id == space && readable.contains(&row.id))
        .map(|row| row.id)
        .collect();
    if resolved
        .iter()
        .any(|id| id.is_none_or(|id| !found.contains(&id)))
    {
        return Err(TaskError::Validation {
            field: "blocked_by",
            code: "invalid",
            detail: message!(messages, "core-validation-failed-other-task"),
        });
    }
    Ok(rows)
}

fn knowledge_refusal() -> TaskError {
    TaskError::Validation {
        field: "knowledge",
        code: "invalid",
        detail: message!(messages, "core-validation-failed-knowledge-entry"),
    }
}

/// The entries named by paths or IDs, in the order given, each once.
async fn checked_knowledge(
    (state, caller): (&LibraryState, &Caller),
    tx: &DatabaseTransaction,
    space: Uuid,
    references: &[String],
) -> Result<Vec<Uuid>, TaskError> {
    let (id_refs, path_keys, parsed) = parse_knowledge_refs(references)?;
    let repo = KnowledgeRepository::builder().connection(tx).build();
    let by_id = if id_refs.is_empty() {
        Vec::new()
    } else {
        Box::pin(repo.by_ids(&id_refs)).await?
    };
    let by_path = if path_keys.is_empty() {
        Vec::new()
    } else {
        Box::pin(repo.by_path_keys(&space.to_string(), &path_keys)).await?
    };
    let entries: Vec<_> = parsed
        .into_iter()
        .map(|item| match item {
            Ok(id) => by_id
                .iter()
                .find(|row| row.id == id && row.space_id == space && row.deleted_at.is_none()),
            Err(key) => by_path
                .iter()
                .find(|row| row.path_key.as_ref() == Some(&key) && row.deleted_at.is_none()),
        })
        .map(|row| row.cloned().ok_or_else(knowledge_refusal))
        .collect::<Result<_, _>>()?;
    let mut seen = HashSet::new();
    let unique: Vec<_> = entries
        .into_iter()
        .filter(|entry| seen.insert(entry.id))
        .collect();
    let ids: Vec<_> = unique.iter().map(|entry| entry.id).collect();
    let readable: HashSet<_> = Box::pin(readable_entries(state, tx, Some(caller), unique))
        .await?
        .into_iter()
        .map(|entry| entry.id)
        .collect();
    if ids.iter().any(|id| !readable.contains(id)) {
        return Err(knowledge_refusal());
    }
    Ok(ids)
}

type ParsedKnowledgeRefs = (Vec<Uuid>, Vec<String>, Vec<Result<Uuid, String>>);

fn parse_knowledge_refs(references: &[String]) -> Result<ParsedKnowledgeRefs, TaskError> {
    let mut id_refs = Vec::new();
    let mut path_keys = Vec::new();
    let mut parsed = Vec::with_capacity(references.len());
    for reference in references {
        match Reference::parse(reference) {
            Reference::Id(id) => {
                id_refs.push(id);
                parsed.push(Ok(id));
            }
            Reference::Name(name) if is_id_shaped(name) => return Err(knowledge_refusal()),
            Reference::Name(path) => {
                KnowledgeTarget::new(Some(path.to_owned()), None)
                    .map_err(|_| knowledge_refusal())?;
                let key = path.to_lowercase();
                path_keys.push(key.clone());
                parsed.push(Err(key));
            }
        }
    }
    id_refs.sort_unstable();
    id_refs.dedup();
    path_keys.sort_unstable();
    path_keys.dedup();
    Ok((id_refs, path_keys, parsed))
}

/// Queues one notice for each blocked task and canceled blocker, to whoever plans the blocked task now.
async fn queue_new_plan_notices(
    write: &mut Write<'_>,
    tenant: &str,
    blocked: &[(&task::Model, Uuid)],
    told: &[(Uuid, Uuid)],
) -> anyhow::Result<()> {
    if blocked.is_empty() {
        return Ok(());
    }
    let goals: Vec<_> = blocked
        .iter()
        .filter_map(|(row, _)| row.goal_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let pursuers: HashMap<_, _> = GoalPursuitRepository::builder()
        .connection(write.transaction())
        .build()
        .latest_for(&goals)
        .await?
        .into_iter()
        .filter(|row| row.ended_at.is_none())
        .map(|row| (row.goal_id, row.agent_id))
        .collect();
    let told_by_child: HashMap<Uuid, Uuid> = told.iter().copied().collect();
    let tenant = require_stored_id(tenant)?;
    let now = stored_time(write.now_millis()?)?;
    for (row, blocker) in blocked {
        let pursuer = row.goal_id.and_then(|id| pursuers.get(&id).copied());
        if let Some(agent) = pursuer.or(row.planner_agent_id) {
            if row.parent_id == Some(*blocker) && told_by_child.get(&row.id) == Some(&agent) {
                continue;
            }
            write.queue_arrival(
                tenant,
                NewArrival::upstream_canceled((row.space_id, agent), row.id, *blocker, None, now),
            );
        }
    }
    Ok(())
}
