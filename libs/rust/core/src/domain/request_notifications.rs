use std::collections::{BTreeSet, HashMap, HashSet};

use anyhow::Result;
use chrono::{DateTime, Utc};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::{
    ColumnTrait, ConnectionTrait, DatabaseTransaction, DbErr, EntityTrait, QueryFilter, QueryOrder,
    QuerySelect,
};
use serde_json::Value;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::goals::AchievementValues;
use super::key::{KeyKind, format_key};
use super::live::{readable_live_goals, readable_live_tasks_by_policy};
use super::notification_reads::namespace_slugs_in;
use super::people::people_names;
use super::person_request_list::{
    AchievementWords, OwnershipAsk, compose_ownership_ask, erase_request_titles,
    join_approval_action, request_targets_task,
};
use super::request_ask::{inbox_destination, inbox_with_request};
use super::space_access::readable_space_roles;
use super::spaces::space_address;
use super::stored_reason::{
    HostWordsColumn, TextKey, decode_host_target, decode_option_item, decode_request_prompt,
};
use crate::entity::{
    space as sspace, space_goal, space_person_request as spr, space_request_assignment as sra,
    space_slug as spslug, space_task as stask,
};
use crate::repository::{
    GoalRepository, KnowledgeProposalRepository, PersonRequestRepository, TaskRepository,
    WaitingRequestRepository, WaitingSelection,
};
use crate::{Caller, CallerPolicy, TargetKind};

const READ_BATCH: usize = 500;

/// One question to compare with its earlier questions in Core's current request rows.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct IdenticalQuestionAsk {
    pub request_id: Uuid,
    pub person_id: Uuid,
    pub tenant_id: Uuid,
    pub earlier: Vec<Uuid>,
}

/// Current state of a request for one waiting reader.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RequestNotificationRead {
    Closed,
    Open(Box<RequestNotificationFacts>),
}

/// Facts of one open request waiting on a reader.
#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RequestNotificationFacts {
    pub space_id: Option<Uuid>,
    pub asker_agent_id: Option<Uuid>,
    pub asker_person_id: Uuid,
    pub kind: String,
    pub words: String,
    pub options: Vec<String>,
    pub target_key: Option<String>,
    /// A title the reader may see, or the request's Host target label.
    pub target_title: Option<String>,
    /// A target removed since the request was written.
    #[builder(default = None)]
    pub missing_target: Option<TargetKind>,
    pub blocking_since: Option<DateTime<Utc>>,
    pub waiting_since: DateTime<Utc>,
    pub passed_from: Option<Uuid>,
    pub link: String,
    pub identical_open: u32,
    #[builder(default = false)]
    pub offer: bool,
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(super) struct QuestionKey {
    requested_by: Uuid,
    requester_agent_id: Option<Uuid>,
    prompt: TextKey,
    options: Vec<TextKey>,
}

struct OpenContext<'a> {
    catalogs: &'a lorebay_messages::Catalogs,
    web_base: &'a str,
    tenant_id: String,
    namespace_slug: Option<String>,
    tasks: TargetNames,
    goals: TargetNames,
    goal_owners: HashMap<Uuid, Uuid>,
    person_names: HashMap<Uuid, String>,
    assignments: HashMap<Uuid, (DateTime<Utc>, Option<Uuid>)>,
    space_slugs: HashMap<Uuid, String>,
    space_names: HashMap<Uuid, String>,
    agent_names: HashMap<Uuid, String>,
    identical_counts: HashMap<QuestionKey, u32>,
    rationales: HashMap<Uuid, String>,
}

pub(super) type TargetNames = HashMap<Uuid, (i64, Option<String>)>;

/// Returns the `(request_id, person_id)` pairs whose question is identical to one of their
/// earlier open questions waiting on that person.
pub async fn identical_questions_in(
    c: &impl ConnectionTrait,
    asks: &[IdenticalQuestionAsk],
) -> Result<HashSet<(Uuid, Uuid)>, DbErr> {
    if asks.is_empty() {
        return Ok(HashSet::new());
    }
    let tenants = unique_ids(&asks.iter().map(|ask| ask.tenant_id).collect::<Vec<_>>());
    let mut ids: Vec<Uuid> = asks.iter().map(|ask| ask.request_id).collect();
    ids.extend(asks.iter().flat_map(|ask| ask.earlier.iter().copied()));
    let now = super::live_database_now(c).await?;
    let repo = PersonRequestRepository::builder().connection(c).build();
    let mut rows = HashMap::new();
    for chunk in unique_ids(&ids).chunks(READ_BATCH) {
        let found = spr::Entity::find()
            .filter(spr::Column::TenantId.is_in(tenants.iter().copied()))
            .filter(spr::Column::Id.is_in(chunk.iter().copied()))
            .all(c)
            .await?;
        let reopened = super::goals::reopened_gates_for_rows(c, &found, now).await?;
        let pending: HashMap<_, _> = repo
            .pending_ids_at(chunk, now, &reopened)
            .await?
            .into_iter()
            .collect();
        rows.extend(
            found
                .into_iter()
                .filter_map(|mut row| as_pending(&mut row, &pending).then_some((row.id, row))),
        );
    }
    let mut identical = HashSet::new();
    for ask in asks {
        let Some(candidate) = rows.get(&ask.request_id).filter(|row| {
            row.tenant_id == ask.tenant_id && open_question_waiting_on(row, ask.person_id)
        }) else {
            continue;
        };
        let key = question_key(candidate);
        let matches = ask.earlier.iter().any(|id| {
            rows.get(id).is_some_and(|row| {
                row.tenant_id == ask.tenant_id
                    && open_question_waiting_on(row, ask.person_id)
                    && question_key(row) == key
            })
        });
        if matches {
            identical.insert((ask.request_id, ask.person_id));
        }
    }
    Ok(identical)
}

/// Reads a row as it stands: pending, waiting on whom a due Not me may have put it back to.
fn as_pending(row: &mut spr::Model, pending: &HashMap<Uuid, Option<Uuid>>) -> bool {
    let Some(&waits_on) = pending.get(&row.id) else {
        return false;
    };
    row.status = "pending".into();
    row.waits_on = waits_on;
    true
}

/// Reads current request facts and titles the recipient may read.
pub async fn request_notifications_in(
    tx: &DatabaseTransaction,
    reader: (&dyn CallerPolicy, &Caller),
    (web_base, catalogs): (&str, &lorebay_messages::Catalogs),
    request_ids: &[Uuid],
) -> Result<HashMap<Uuid, RequestNotificationRead>> {
    let ids = unique_ids(request_ids);
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let (_, caller) = reader;
    let tenant_id = caller.tenant_id.parse::<Uuid>()?;
    let person_id = caller.person_id().parse::<Uuid>()?;
    let now = super::live_database_now(tx).await?;
    let repo = PersonRequestRepository::builder().connection(tx).build();
    let mut out = HashMap::new();
    let mut open = Vec::new();
    for chunk in ids.chunks(READ_BATCH) {
        let rows = spr::Entity::find()
            .filter(spr::Column::TenantId.eq(tenant_id))
            .filter(spr::Column::Id.is_in(chunk.iter().copied()))
            .all(tx)
            .await?;
        let reopened = super::goals::reopened_gates_for_rows(tx, &rows, now).await?;
        let pending: HashMap<_, _> = repo
            .pending_ids_at(chunk, now, &reopened)
            .await?
            .into_iter()
            .collect();
        for mut row in rows {
            if as_pending(&mut row, &pending) && row.waits_on == Some(person_id) {
                open.push(row);
            } else {
                out.insert(row.id, RequestNotificationRead::Closed);
            }
        }
    }
    if open.is_empty() {
        return Ok(out);
    }
    let context = load_open_context(
        tx,
        (web_base, catalogs),
        (tenant_id, person_id),
        &open,
        (now, reader),
    )
    .await?;
    let mut erase_titles = erase_request_titles(tx, reader, tenant_id, &open).await?;
    for mut row in open {
        if let Some(title) = erase_titles.remove(&row.id) {
            row.prompt = Some(title);
        }
        if let Some(facts) = build_open_facts(&row, &context) {
            out.insert(row.id, RequestNotificationRead::Open(Box::new(facts)));
        }
    }
    Ok(out)
}

/// Returns each agent's sponsor among `agent_ids` that still has a visible request waiting on `person_id`.
pub async fn waiting_agent_sponsors_in(
    c: &impl ConnectionTrait,
    tenant_id: Uuid,
    person_id: Uuid,
    agent_ids: &[Uuid],
) -> Result<HashMap<Uuid, Uuid>, DbErr> {
    let now = super::live_database_now(c).await?;
    let tenant = tenant_id.to_string();
    let person = person_id.to_string();
    let reopened = super::goals::reopened_gates(
        c,
        super::goals::GateScope::Tenant(tenant.as_str(), None),
        now,
    )
    .await?;
    let repo = WaitingRequestRepository::builder()
        .now(now)
        .connection(c)
        .tenant(tenant.as_str())
        .person(person.as_str())
        .reopened_gates(reopened)
        .build();
    let wanted: HashSet<_> = agent_ids.iter().copied().collect();
    Ok(repo
        .agent_counts_in(&WaitingSelection::default())
        .await?
        .into_keys()
        .filter(|(_, agent)| wanted.contains(agent))
        .map(|(sponsor, agent)| (agent, sponsor))
        .collect())
}

async fn load_open_context<'a>(
    tx: &DatabaseTransaction,
    (web_base, catalogs): (&'a str, &'a lorebay_messages::Catalogs),
    (tenant_id, person_id): (Uuid, Uuid),
    open: &[spr::Model],
    (now, reader): (DateTime<Utc>, (&dyn CallerPolicy, &Caller)),
) -> Result<OpenContext<'a>> {
    let namespace_slug = namespace_slugs_in(tx, &[tenant_id])
        .await?
        .remove(&tenant_id);
    let tasks = load_task_targets(tx, tenant_id, open).await?;
    let goals = load_goal_targets(tx, open).await?;
    let goal_owners: HashMap<Uuid, Uuid> =
        goals.iter().map(|g| (g.id, g.owner_person_id)).collect();
    let (tasks, goals) = target_names(tx, reader, tasks, goals).await?;
    let person_names =
        load_ownership_person_names(tx, tenant_id, open, (&goals, &goal_owners)).await?;
    let assignments = load_assignments(tx, tenant_id, person_id, open).await?;
    let space_slugs = load_space_slugs(tx, tenant_id, open).await?;
    let (space_names, agent_names) = load_join_names(tx, (tenant_id, person_id), open).await?;
    let identical_counts = load_identical_counts(tx, tenant_id, person_id, open, now).await?;
    let rationales = load_rationales(tx, open).await?;
    Ok(OpenContext {
        catalogs,
        web_base,
        tenant_id: tenant_id.to_string(),
        namespace_slug,
        tasks,
        goals,
        goal_owners,
        person_names,
        assignments,
        space_slugs,
        space_names,
        agent_names,
        identical_counts,
        rationales,
    })
}

/// The first reason given with a change each Knowledge request still waits on, else the first.
async fn load_rationales(
    tx: &DatabaseTransaction,
    open: &[spr::Model],
) -> Result<HashMap<Uuid, String>, DbErr> {
    let ids: Vec<Uuid> = open
        .iter()
        .filter(|row| row.kind == "knowledge")
        .map(|row| row.id)
        .collect();
    let repo = KnowledgeProposalRepository::builder()
        .connection(tx)
        .build();
    let mut children = Vec::new();
    for chunk in ids.chunks(READ_BATCH) {
        children.extend(repo.children(chunk).await?);
    }
    children.sort_by_key(|(child, _)| child.status != "pending");
    let mut rationales = HashMap::new();
    for (child, _) in children {
        if child.erased_at.is_none()
            && let Some(rationale) = child.rationale
        {
            rationales.entry(child.request_id).or_insert(rationale);
        }
    }
    Ok(rationales)
}

async fn load_task_targets(
    c: &impl ConnectionTrait,
    tenant_id: Uuid,
    open: &[spr::Model],
) -> Result<Vec<stask::Model>, DbErr> {
    let task_ids: Vec<Uuid> = open
        .iter()
        .filter(|row| row.host_target.is_none())
        .filter(|row| !row.from_task_deleted)
        .filter(|row| request_targets_task(&row.kind))
        .filter_map(|row| row.from_task_id)
        .collect();
    let mut tasks = TaskRepository::builder()
        .connection(c)
        .build()
        .by_ids(&task_ids)
        .await?;
    tasks.retain(|task| task.tenant_id == tenant_id);
    Ok(tasks)
}

pub(super) async fn target_names(
    tx: &DatabaseTransaction,
    (policy, caller): (&dyn CallerPolicy, &Caller),
    tasks: Vec<stask::Model>,
    goals: Vec<space_goal::Model>,
) -> Result<(TargetNames, TargetNames)> {
    if tasks.is_empty() && goals.is_empty() {
        return Ok((HashMap::new(), HashMap::new()));
    }
    let spaces: Vec<_> = tasks
        .iter()
        .map(|task| task.space_id)
        .chain(goals.iter().map(|goal| goal.space_id))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let roles = readable_space_roles(tx, caller, &spaces).await?;
    let candidates: Vec<_> = tasks
        .iter()
        .filter(|task| roles.contains_key(&task.space_id))
        .cloned()
        .collect();
    let readable_tasks =
        readable_live_tasks_by_policy(policy, tx, Some(caller), &candidates).await?;
    let candidates = goals
        .iter()
        .filter(|goal| roles.contains_key(&goal.space_id));
    let readable_goals = readable_live_goals(policy, tx, Some(caller), candidates).await?;
    let tasks = tasks.into_iter().map(|task| {
        let readable = readable_tasks.contains(&task.id);
        (task.id, (task.number, readable.then_some(task.title)))
    });
    let goals = goals.into_iter().map(|goal| {
        let readable = readable_goals.contains(&goal.id);
        (goal.id, (goal.number, readable.then_some(goal.title)))
    });
    Ok((tasks.collect(), goals.collect()))
}

async fn load_assignments(
    c: &impl ConnectionTrait,
    tenant_id: Uuid,
    person_id: Uuid,
    open: &[spr::Model],
) -> Result<HashMap<Uuid, (DateTime<Utc>, Option<Uuid>)>, DbErr> {
    let request_ids: Vec<Uuid> = open.iter().map(|row| row.id).collect();
    let mut assignments = HashMap::new();
    for chunk in unique_ids(&request_ids).chunks(READ_BATCH) {
        let rows: Vec<(Uuid, Option<Uuid>, DateTimeWithTimeZone)> = sra::Entity::find()
            .select_only()
            .columns([
                sra::Column::RequestId,
                sra::Column::FromPersonId,
                sra::Column::CreatedAt,
            ])
            .filter(sra::Column::TenantId.eq(tenant_id))
            .filter(sra::Column::RequestId.is_in(chunk.iter().copied()))
            .filter(sra::Column::ToPersonId.eq(person_id))
            .order_by_asc(sra::Column::CreatedAt)
            .order_by_asc(sra::Column::Id)
            .into_tuple()
            .all(c)
            .await?;
        assignments.extend(
            rows.into_iter()
                .map(|(request_id, from, at)| (request_id, (at.with_timezone(&Utc), from))),
        );
    }
    Ok(assignments)
}

async fn load_space_slugs(
    c: &impl ConnectionTrait,
    tenant_id: Uuid,
    open: &[spr::Model],
) -> Result<HashMap<Uuid, String>, DbErr> {
    let space_ids: Vec<Uuid> = open.iter().filter_map(|row| row.space_id).collect();
    let mut slugs = HashMap::new();
    for chunk in unique_ids(&space_ids).chunks(READ_BATCH) {
        let rows: Vec<(Uuid, String)> = spslug::Entity::find()
            .select_only()
            .columns([spslug::Column::SpaceId, spslug::Column::Slug])
            .filter(spslug::Column::TenantId.eq(tenant_id))
            .filter(spslug::Column::SpaceId.is_in(chunk.iter().copied()))
            .filter(spslug::Column::RetainedAt.is_null())
            .into_tuple()
            .all(c)
            .await?;
        slugs.extend(rows);
    }
    Ok(slugs)
}

async fn load_join_names(
    c: &impl ConnectionTrait,
    (tenant_id, person_id): (Uuid, Uuid),
    open: &[spr::Model],
) -> Result<(HashMap<Uuid, String>, HashMap<Uuid, String>), DbErr> {
    let space_ids: Vec<Uuid> = open
        .iter()
        .filter(|row| row.kind == "agent_join")
        .filter_map(|row| row.space_id)
        .collect();
    let mut spaces = HashMap::new();
    let mut agents = HashMap::new();
    for chunk in unique_ids(&space_ids).chunks(READ_BATCH) {
        let rows: Vec<(Uuid, String)> = sspace::Entity::find()
            .select_only()
            .columns([sspace::Column::Id, sspace::Column::Name])
            .filter(sspace::Column::TenantId.eq(tenant_id))
            .filter(sspace::Column::Id.is_in(chunk.iter().copied()))
            .into_tuple()
            .all(c)
            .await?;
        spaces.extend(rows);
        let tenant = tenant_id.to_string();
        let reader = person_id.to_string();
        agents.extend(super::agent_names::agent_names_for(c, &tenant, chunk, &reader).await?);
    }
    Ok((spaces, agents))
}

async fn load_identical_counts(
    c: &impl ConnectionTrait,
    tenant_id: Uuid,
    person_id: Uuid,
    open: &[spr::Model],
    now: DateTime<Utc>,
) -> Result<HashMap<QuestionKey, u32>, DbErr> {
    let askers: Vec<Uuid> = open
        .iter()
        .filter(|row| row.kind == "question")
        .map(|row| row.requested_by)
        .collect();
    let repo = PersonRequestRepository::builder().connection(c).build();
    let mut counts = HashMap::new();
    for chunk in unique_ids(&askers).chunks(READ_BATCH) {
        let rows = spr::Entity::find()
            .filter(spr::Column::TenantId.eq(tenant_id))
            .filter(spr::Column::Status.eq("pending"))
            .filter(spr::Column::Kind.eq("question"))
            .filter(spr::Column::WaitsOn.eq(person_id))
            .filter(spr::Column::RequestedBy.is_in(chunk.iter().copied()))
            .all(c)
            .await?;
        for batch in rows.chunks(READ_BATCH) {
            let ids: Vec<_> = batch.iter().map(|row| row.id).collect();
            let reopened = super::goals::reopened_gates_for_rows(c, batch, now).await?;
            let pending: HashMap<_, _> = repo
                .pending_ids_at(&ids, now, &reopened)
                .await?
                .into_iter()
                .collect();
            for row in batch.iter().filter(|row| pending.contains_key(&row.id)) {
                *counts.entry(question_key(row)).or_insert(0) += 1;
            }
        }
    }
    Ok(counts)
}

fn open_link(row: &spr::Model, context: &OpenContext<'_>) -> Option<String> {
    let namespace = context.namespace_slug.as_deref()?;
    match (row.space_id, row.number) {
        (Some(space_id), Some(number)) => {
            let slug = context.space_slugs.get(&space_id)?;
            Some(format!(
                "{}/requests/{}",
                space_address(context.web_base, namespace, slug),
                format_key(KeyKind::Request, number)
            ))
        }
        (Some(_), None) => None,
        (None, _) => Some(inbox_with_request(
            &inbox_destination(context.web_base, &context.tenant_id),
            row.id,
        )),
    }
}

async fn load_ownership_person_names(
    c: &impl ConnectionTrait,
    tenant_id: Uuid,
    open: &[spr::Model],
    (goals, goal_owners): (&TargetNames, &HashMap<Uuid, Uuid>),
) -> Result<HashMap<Uuid, String>, DbErr> {
    let mut ids = BTreeSet::new();
    for row in open.iter().filter(|row| row.kind == "ownership") {
        ids.insert(row.requested_by);
        ids.extend(row.waits_on);
        if let Some(goal_id) = row.goal_id
            && goals
                .get(&goal_id)
                .is_some_and(|(_, title)| title.is_some())
        {
            ids.extend(goal_owners.get(&goal_id).copied());
        }
    }
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let keys: Vec<String> = ids.into_iter().map(|id| id.to_string()).collect();
    let names = people_names(c, &tenant_id.to_string(), &keys).await?;
    Ok(names
        .into_iter()
        .filter_map(|(id, name)| Some((id.parse().ok()?, name)))
        .collect())
}

fn open_request_words(
    row: &spr::Model,
    context: &OpenContext<'_>,
    (target_key, target_title): (Option<&str>, Option<&str>),
) -> Option<String> {
    Some(match row.kind.as_str() {
        "agent_join" => {
            let space_id = row.space_id?;
            let agent_id = row.requester_agent_id?;
            join_approval_action(
                context.agent_names.get(&agent_id)?,
                context.space_names.get(&space_id)?,
            )
        }
        "ownership" => {
            let goal_id = row.goal_id?;
            let key = target_key?;
            let offerer = context.person_names.get(&row.requested_by)?;
            let recipient = row
                .waits_on
                .and_then(|id| context.person_names.get(&id))
                .map(String::as_str);
            let owner = target_title.and_then(|_| {
                context
                    .goal_owners
                    .get(&goal_id)
                    .and_then(|id| context.person_names.get(id))
                    .map(String::as_str)
            });
            compose_ownership_ask(
                OwnershipAsk::builder()
                    .offerer(offerer.as_str())
                    .goal_key(key)
                    .title(target_title)
                    .owner(owner)
                    .recipient(recipient)
                    .withdrawn(row.status == "withdrawn")
                    .build(),
            )
            .english()
        }
        "knowledge" => context.rationales.get(&row.id).cloned().unwrap_or_default(),
        _ => request_row_words(row, context.catalogs)?,
    })
}

pub(super) fn request_row_words(
    row: &spr::Model,
    catalogs: &lorebay_messages::Catalogs,
) -> Option<String> {
    Some(match row.kind.as_str() {
        // The stored prompt is the server's label, which an email would quote as the asker's.
        "goal_proposal" | "goal_change" => row
            .values
            .as_ref()?
            .get("lines")?
            .as_array()?
            .iter()
            .filter_map(Value::as_str)
            .find_map(|line| line.strip_prefix("Outcome: "))?
            .to_owned(),
        "achievement" => AchievementWords::builder()
            .checks(AchievementValues::read(row).ok()?.checks)
            .build()
            .wordings(),
        _ => decode_request_prompt(row, catalogs)
            .map(|decoded| decoded.text)
            .unwrap_or_default(),
    })
}

fn build_open_facts(
    row: &spr::Model,
    context: &OpenContext<'_>,
) -> Option<RequestNotificationFacts> {
    let (target_key, target_title, missing_target) = target(row, context);
    let link = open_link(row, context)?;
    let (waiting_since, passed_from) = context
        .assignments
        .get(&row.id)
        .map_or((row.created_at.with_timezone(&Utc), None), |(at, from)| {
            (*at, *from)
        });
    let words = open_request_words(
        row,
        context,
        (target_key.as_deref(), target_title.as_deref()),
    )?;
    let identical_open = if row.kind == "question" {
        context
            .identical_counts
            .get(&question_key(row))
            .copied()
            .unwrap_or(1)
    } else {
        1
    };
    Some(RequestNotificationFacts {
        space_id: row.space_id,
        asker_agent_id: row.requester_agent_id,
        asker_person_id: row.requested_by,
        kind: row.kind.clone(),
        words,
        options: option_labels(row, context.catalogs),
        target_key,
        target_title,
        missing_target,
        blocking_since: row.blocking.then(|| row.created_at.with_timezone(&Utc)),
        waiting_since,
        passed_from,
        link,
        identical_open,
        offer: row.take_option_id.is_some(),
    })
}

async fn load_goal_targets(
    c: &impl ConnectionTrait,
    open: &[spr::Model],
) -> Result<Vec<space_goal::Model>, DbErr> {
    let ids: Vec<_> = open
        .iter()
        .filter(|row| row.host_target.is_none())
        .filter_map(|row| row.goal_id)
        .collect();
    GoalRepository::builder()
        .connection(c)
        .build()
        .by_ids(&unique_ids(&ids))
        .await
}

fn target(
    row: &spr::Model,
    context: &OpenContext<'_>,
) -> (Option<String>, Option<String>, Option<TargetKind>) {
    if let Some(value) = &row.host_target {
        let title = decode_host_target(value, context.catalogs).map(|target| target.title);
        return (None, title, None);
    }
    let (key, kind, name) = if let Some(id) = row.goal_id {
        (KeyKind::Goal, TargetKind::Goal, context.goals.get(&id))
    } else if request_targets_task(&row.kind)
        && (row.from_task_deleted || row.from_task_id.is_some())
    {
        let task = row.from_task_id.filter(|_| !row.from_task_deleted);
        (
            KeyKind::Task,
            TargetKind::Task,
            task.and_then(|id| context.tasks.get(&id)),
        )
    } else {
        return (None, None, None);
    };
    match name {
        Some((number, title)) => (Some(format_key(key, *number)), title.clone(), None),
        None => (None, None, Some(kind)),
    }
}

fn open_question_waiting_on(row: &spr::Model, person_id: Uuid) -> bool {
    row.kind == "question" && row.status == "pending" && row.waits_on == Some(person_id)
}

pub(super) fn question_key(row: &spr::Model) -> QuestionKey {
    let host_words = HostWordsColumn::from_row(row);
    QuestionKey {
        requested_by: row.requested_by,
        requester_agent_id: row.requester_agent_id,
        prompt: TextKey::from_pair(row.prompt.as_deref(), host_words.prompt.as_ref()),
        options: option_keys(row),
    }
}

fn option_keys(row: &spr::Model) -> Vec<TextKey> {
    row.options
        .as_ref()
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    TextKey::from_object(item.as_object()?, "label", ("label_code", "label_values"))
                })
                .collect()
        })
        .unwrap_or_default()
}

fn option_labels(row: &spr::Model, catalogs: &lorebay_messages::Catalogs) -> Vec<String> {
    row.options
        .as_ref()
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    decode_option_item(item, catalogs).map(|(_, label, _)| label.text)
                })
                .collect()
        })
        .unwrap_or_default()
}

fn unique_ids(ids: &[Uuid]) -> Vec<Uuid> {
    ids.iter()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}
