use std::collections::{BTreeSet, HashMap, HashSet};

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
use super::live::{ReadRecord, readable_live_tasks_by_policy, readable_records_by_policy};
use super::notification_reads::namespace_slugs_in;
use super::person_request_list::{AchievementWords, join_approval_action};
use super::request_ask::{inbox_destination, inbox_with_request};
use super::space_access::readable_space_roles;
use super::spaces::space_address;
use crate::entity::{
    space as sspace, space_goal, space_person_request as spr, space_request_assignment as sra,
    space_slug as spslug, space_task as stask,
};
use crate::repository::{
    GoalRepository, PersonRequestRepository, WaitingRequestRepository, WaitingSelection,
};
use crate::{Caller, CallerPolicy, HostTarget, TargetKind};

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
    pub relayable: bool,
    pub asker_agent_id: Option<Uuid>,
    pub asker_person_id: Uuid,
    pub kind: String,
    pub words: String,
    pub options: Vec<String>,
    pub target_key: Option<String>,
    /// A title the reader may see, or the request's Host target label.
    pub target_title: Option<String>,
    /// A target removed since the request was written.
    #[builder(default)]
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
    prompt: Option<String>,
    options: Vec<String>,
}

struct OpenContext<'a> {
    web_base: &'a str,
    tenant_id: String,
    namespace_slug: Option<String>,
    tasks: TargetNames,
    goals: TargetNames,
    assignments: HashMap<Uuid, (DateTime<Utc>, Option<Uuid>)>,
    space_slugs: HashMap<Uuid, String>,
    space_names: HashMap<Uuid, String>,
    agent_names: HashMap<Uuid, String>,
    identical_counts: HashMap<QuestionKey, u32>,
}

type TargetNames = HashMap<Uuid, (i64, Option<String>)>;
type TargetReader<'a> = (&'a DatabaseTransaction, &'a dyn CallerPolicy, &'a Caller);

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
        let pending: HashMap<_, _> = repo.pending_ids_at(chunk, now).await?.into_iter().collect();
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

/// Reads current request facts without task or goal titles.
pub async fn request_notifications_in(
    c: &impl ConnectionTrait,
    web_base: &str,
    tenant_id: Uuid,
    person_id: Uuid,
    request_ids: &[Uuid],
) -> Result<HashMap<Uuid, RequestNotificationRead>, DbErr> {
    request_notifications_on(c, web_base, (tenant_id, person_id), request_ids, None).await
}

/// Reads current request facts and titles the recipient may read.
pub async fn read_request_notifications_in(
    tx: &DatabaseTransaction,
    (policy, caller): (&dyn CallerPolicy, &Caller),
    web_base: &str,
    request_ids: &[Uuid],
) -> anyhow::Result<HashMap<Uuid, RequestNotificationRead>> {
    let recipient = (caller.tenant_id.parse()?, caller.person_id().parse()?);
    Ok(request_notifications_on(
        tx,
        web_base,
        recipient,
        request_ids,
        Some((tx, policy, caller)),
    )
    .await?)
}

async fn request_notifications_on(
    c: &impl ConnectionTrait,
    web_base: &str,
    (tenant_id, person_id): (Uuid, Uuid),
    request_ids: &[Uuid],
    reader: Option<TargetReader<'_>>,
) -> Result<HashMap<Uuid, RequestNotificationRead>, DbErr> {
    let ids = unique_ids(request_ids);
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let now = super::live_database_now(c).await?;
    let repo = PersonRequestRepository::builder().connection(c).build();
    let mut out = HashMap::new();
    let mut open = Vec::new();
    for chunk in ids.chunks(READ_BATCH) {
        let rows = spr::Entity::find()
            .filter(spr::Column::TenantId.eq(tenant_id))
            .filter(spr::Column::Id.is_in(chunk.iter().copied()))
            .all(c)
            .await?;
        let pending: HashMap<_, _> = repo.pending_ids_at(chunk, now).await?.into_iter().collect();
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
    let context =
        load_open_context(c, web_base, (tenant_id, person_id), &open, (now, reader)).await?;
    for row in open {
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
    let repo = WaitingRequestRepository::builder()
        .now(now)
        .connection(c)
        .tenant(tenant.as_str())
        .person(person.as_str())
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
    c: &impl ConnectionTrait,
    web_base: &'a str,
    (tenant_id, person_id): (Uuid, Uuid),
    open: &[spr::Model],
    (now, reader): (DateTime<Utc>, Option<TargetReader<'_>>),
) -> Result<OpenContext<'a>, DbErr> {
    let namespace_slug = namespace_slugs_in(c, &[tenant_id])
        .await?
        .remove(&tenant_id);
    let tasks = load_task_targets(c, tenant_id, open).await?;
    let goals = load_goal_targets(c, open).await?;
    let (tasks, goals) = target_names(tasks, goals, reader)
        .await
        .map_err(|error| DbErr::Custom(error.to_string()))?;
    let assignments = load_assignments(c, tenant_id, person_id, open).await?;
    let space_slugs = load_space_slugs(c, tenant_id, open).await?;
    let (space_names, agent_names) = load_join_names(c, (tenant_id, person_id), open).await?;
    let identical_counts = load_identical_counts(c, tenant_id, person_id, open, now).await?;
    Ok(OpenContext {
        web_base,
        tenant_id: tenant_id.to_string(),
        namespace_slug,
        tasks,
        goals,
        assignments,
        space_slugs,
        space_names,
        agent_names,
        identical_counts,
    })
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
        .filter(|row| matches!(row.kind.as_str(), "question" | "approval" | "result"))
        .filter_map(|row| row.from_task_id)
        .collect();
    let mut tasks = Vec::new();
    for chunk in unique_ids(&task_ids).chunks(READ_BATCH) {
        let rows = stask::Entity::find()
            .filter(stask::Column::TenantId.eq(tenant_id))
            .filter(stask::Column::Id.is_in(chunk.iter().copied()))
            .all(c)
            .await?;
        tasks.extend(rows);
    }
    Ok(tasks)
}

async fn target_names(
    tasks: Vec<stask::Model>,
    goals: Vec<space_goal::Model>,
    reader: Option<TargetReader<'_>>,
) -> anyhow::Result<(TargetNames, TargetNames)> {
    let (readable_tasks, readable_goals) = match reader {
        Some((tx, policy, caller)) if !tasks.is_empty() || !goals.is_empty() => {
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
            let goals = goals
                .iter()
                .filter(|goal| roles.contains_key(&goal.space_id))
                .map(|goal| ReadRecord {
                    tenant_id: goal.tenant_id,
                    space_id: goal.space_id,
                    id: goal.id,
                    target_id: goal.id.to_string(),
                })
                .collect();
            let readable_goals = readable_records_by_policy(
                policy,
                tx,
                Some(caller),
                ("get_goal", TargetKind::Goal),
                goals,
            )
            .await?;
            (readable_tasks, readable_goals)
        }
        _ => (HashSet::new(), HashSet::new()),
    };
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
            let pending: HashMap<_, _> =
                repo.pending_ids_at(&ids, now).await?.into_iter().collect();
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
    let words = match row.kind.as_str() {
        "agent_join" => {
            let space_id = row.space_id?;
            let agent_id = row.requester_agent_id?;
            join_approval_action(
                context.agent_names.get(&agent_id)?,
                context.space_names.get(&space_id)?,
            )
        }
        // The stored prompt is the server's label, which an email would quote as the asker's.
        "achievement" => AchievementWords::builder()
            .checks(AchievementValues::read(row).ok()?.checks)
            .build()
            .wordings(),
        _ => row.prompt.clone().unwrap_or_default(),
    };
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
        relayable: is_relayable(row),
        asker_agent_id: row.requester_agent_id,
        asker_person_id: row.requested_by,
        kind: row.kind.clone(),
        words,
        options: option_labels(row),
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

fn is_relayable(row: &spr::Model) -> bool {
    let kind_ok = matches!(row.kind.as_str(), "knowledge" | "question" | "approval")
        || (row.kind == "achievement"
            && AchievementValues::read(row).is_ok_and(|values| values.claimed == 0));
    kind_ok && row.host_kind.is_none() && row.operation.is_none() && row.space_id.is_some()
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
        let title = serde_json::from_value::<HostTarget>(value.clone())
            .ok()
            .map(|target| target.title);
        return (None, title, None);
    }
    if let Some((number, title)) = row.goal_id.and_then(|id| context.goals.get(&id)) {
        return (
            Some(format_key(KeyKind::Goal, *number)),
            title.clone(),
            None,
        );
    }
    if row.goal_id.is_some() {
        return (None, None, Some(TargetKind::Goal));
    }
    if matches!(row.kind.as_str(), "question" | "approval" | "result") {
        if row.from_task_deleted {
            return (None, None, Some(TargetKind::Task));
        }
        let task = row.from_task_id.and_then(|id| context.tasks.get(&id));
        if let Some((number, title)) = task {
            return (
                Some(format_key(KeyKind::Task, *number)),
                title.clone(),
                None,
            );
        }
        if row.from_task_id.is_some() {
            return (None, None, Some(TargetKind::Task));
        }
    }
    (None, None, None)
}

fn open_question_waiting_on(row: &spr::Model, person_id: Uuid) -> bool {
    row.kind == "question" && row.status == "pending" && row.waits_on == Some(person_id)
}

pub(super) fn question_key(row: &spr::Model) -> QuestionKey {
    QuestionKey {
        requested_by: row.requested_by,
        requester_agent_id: row.requester_agent_id,
        prompt: row.prompt.clone(),
        options: option_labels(row),
    }
}

fn option_labels(row: &spr::Model) -> Vec<String> {
    row.options
        .as_ref()
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.get("label").and_then(Value::as_str).map(str::to_owned))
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

/// Returns the spaces in which the person's live agents may relay a decision.
pub async fn relaying_agent_spaces_in(
    connection: &impl ConnectionTrait,
    tenant_id: Uuid,
    person_id: Uuid,
    agents: &[Uuid],
    spaces: &[Uuid],
) -> Result<HashSet<Uuid>, DbErr> {
    if agents.is_empty() || spaces.is_empty() {
        return Ok(HashSet::new());
    }
    let agents = unique_ids(agents);
    let spaces = unique_ids(spaces);
    let repository = crate::repository::MemberRepository::builder()
        .connection(connection)
        .build();
    let mut result = HashSet::new();
    for chunk in spaces.chunks(READ_BATCH) {
        let sponsors: HashSet<_> = repository
            .active_sponsors_in_spaces(chunk, &[person_id])
            .await?
            .into_iter()
            .filter(|row| row.tenant_id == tenant_id && row.role != "viewer")
            .map(|row| row.space_id)
            .collect();
        for agents in agents.chunks(READ_BATCH) {
            result.extend(
                repository
                    .active_for_agents(chunk, agents)
                    .await?
                    .into_iter()
                    .filter(|row| {
                        row.tenant_id == tenant_id
                            && row.role != "viewer"
                            && sponsors.contains(&row.space_id)
                    })
                    .map(|row| row.space_id),
            );
        }
    }
    Ok(result)
}
