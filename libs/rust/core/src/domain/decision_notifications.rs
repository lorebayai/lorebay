use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::slice::from_ref;

use anyhow::Result;
use chrono::{DateTime, Utc};
use lorebay_storage::{
    ErasureCause, Scope,
    ScopeKind::{Record, Space, Tenant},
    covering_tombstones,
};
use sea_orm::{ColumnTrait, DatabaseTransaction, EntityTrait, QueryFilter, QuerySelect};
use typed_builder::TypedBuilder;
use url::Url;
use uuid::Uuid;

use super::key::{KeyKind, format_key};
use super::notification_reads::inbox_spaces;
use super::person_request_list::request_wire_kind;
use super::request_ask::{inbox_destination, inbox_with_request};
use super::request_decide::option_label;
use super::space_access::readable_space_roles;
use super::spaces::space_address;
use super::stored::require_stored_id;
use crate::entity::{
    event, space_person as person, space_person_request as request, space_task as task,
    space_tenant as tenant,
};
use crate::events::REQUEST_ASKER;
use crate::repository::{GoalRepository, PersonRepository};
use crate::{
    Actor, Allowance, CallContext, CallOperation, CallTarget, Caller, CallerPolicy, HostTarget,
    InboxSpace, Refs, TargetKind, namespace_slugs_in,
};

/// Current authorized facts for one resolved request notification. Absent candidates are denied.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct DecisionNotificationRead {
    pub names: BTreeMap<Uuid, String>,
    pub decider_id: Option<Uuid>,
    pub decision: Option<String>,
    pub request_kind: String,
    pub target_key: Option<String>,
    pub target_title: Option<String>,
    pub words: Option<String>,
    pub space_id: Option<Uuid>,
    pub decided_at: Option<DateTime<Utc>>,
    pub link: Option<Url>,
}

const READ_BATCH: usize = 500;

struct CandidateEvent {
    request_id: Uuid,
    decision_id: Uuid,
    actor_person_id: Option<Uuid>,
    operation: String,
    occurred_at: DateTime<Utc>,
}

struct ReadTargets {
    tasks: HashMap<Uuid, (i64, String)>,
    goals: HashMap<Uuid, (i64, String)>,
    people: HashMap<Uuid, String>,
    erased_targets: HashSet<Uuid>,
    tenant_name: Option<String>,
    namespace: String,
}

struct ErasedRecords {
    targets: HashSet<Uuid>,
    people: HashSet<Uuid>,
}

/// Reads decision notifications in the caller's snapshot, returning nothing for requests the caller
/// cannot open (including askers removed from the space or org).
pub async fn read_decisions_in(
    tx: &DatabaseTransaction,
    caller: &Caller,
    policy: &dyn CallerPolicy,
    web_base: &Url,
    event_ids: &[Uuid],
) -> Result<HashMap<Uuid, DecisionNotificationRead>> {
    caller.person()?;
    let tenant_id = require_stored_id(&caller.tenant_id)?;
    let person_id = require_stored_id(caller.person_id())?;
    let ids = unique_ids(event_ids);
    if ids.is_empty() || !live_reader(tx, caller, tenant_id).await? {
        return Ok(HashMap::new());
    }
    let candidates = load_events(tx, (tenant_id, person_id), &ids).await?;
    if candidates.is_empty() {
        return Ok(HashMap::new());
    }
    let requests = load_requests(tx, (tenant_id, person_id), &candidates).await?;
    let (mut open, places) = filter_accessible(tx, caller, tenant_id, candidates, requests).await?;
    authorize_requests(tx, caller, policy, &mut open).await?;
    if open.is_empty() {
        return Ok(HashMap::new());
    }
    let Some(targets) = load_targets(tx, tenant_id, &open).await? else {
        return Ok(HashMap::new());
    };
    Ok(build_reads(
        (tenant_id, &caller.tenant_id, web_base),
        open,
        &places,
        &targets,
    ))
}

async fn live_reader(tx: &DatabaseTransaction, caller: &Caller, tenant_id: Uuid) -> Result<bool> {
    let people = PersonRepository::builder()
        .connection(tx)
        .build()
        .by_ids(&caller.tenant_id, from_ref(&caller.person_id))
        .await?;
    let person_live = people
        .iter()
        .any(|row| row.removed_at.is_none() && !row.left);
    let tenant_live = tenant::Entity::find_by_id(tenant_id)
        .filter(tenant::Column::DeletedAt.is_null())
        .one(tx)
        .await?
        .is_some();
    if !person_live || !tenant_live {
        return Ok(false);
    }
    let scope = [Scope::builder().kind(Tenant).id(tenant_id).build()];
    Ok(covering_tombstones(tx, &scope).await?.is_empty())
}

async fn load_events(
    tx: &DatabaseTransaction,
    (tenant_id, person_id): (Uuid, Uuid),
    event_ids: &[Uuid],
) -> Result<HashMap<Uuid, CandidateEvent>> {
    let mut out = HashMap::new();
    for chunk in event_ids.chunks(READ_BATCH) {
        let rows = event::Entity::find()
            .filter(event::Column::TenantId.eq(tenant_id))
            .filter(event::Column::Kind.eq("request.resolved"))
            .filter(event::Column::SchemaVersion.eq(1))
            .filter(event::Column::Id.is_in(chunk.iter().copied()))
            .all(tx)
            .await?;
        for row in rows {
            if let Some(parsed) = parse_candidate_event(&row, person_id) {
                out.insert(row.id, parsed);
            }
        }
    }
    Ok(out)
}

fn parse_candidate_event(row: &event::Model, person_id: Uuid) -> Option<CandidateEvent> {
    if row.operation == "WithdrawRequest" {
        return None;
    }
    let refs: Refs = serde_json::from_value(row.refs.clone()).ok()?;
    let record = refs.record.filter(|record| record.kind == "request")?;
    let kind = row.metadata.get("kind")?.as_str()?;
    if !matches!(kind, "question" | "approval") {
        return None;
    }
    let asker: Uuid = row.metadata.get(REQUEST_ASKER)?.as_str()?.parse().ok()?;
    if asker != person_id {
        return None;
    }
    let decision_id: Uuid = row.metadata.get("decision")?.as_str()?.parse().ok()?;
    let actor_person_id = row
        .actor
        .as_ref()
        .and_then(|actor| serde_json::from_value::<Actor>(actor.clone()).ok())
        .map(|actor| actor.person_id);
    Some(CandidateEvent {
        request_id: record.id,
        decision_id,
        actor_person_id,
        operation: row.operation.clone(),
        occurred_at: row.occurred_at.to_utc(),
    })
}

async fn load_requests(
    tx: &DatabaseTransaction,
    (tenant_id, person_id): (Uuid, Uuid),
    candidates: &HashMap<Uuid, CandidateEvent>,
) -> Result<HashMap<Uuid, request::Model>> {
    let ids = unique_ids(
        &candidates
            .values()
            .map(|candidate| candidate.request_id)
            .collect::<Vec<_>>(),
    );
    let mut rows = HashMap::new();
    for chunk in ids.chunks(READ_BATCH) {
        let found = request::Entity::find()
            .filter(request::Column::TenantId.eq(tenant_id))
            .filter(request::Column::Id.is_in(chunk.iter().copied()))
            .all(tx)
            .await?;
        for row in found {
            if row.requested_by == person_id
                && row.requester_agent_id.is_none()
                && matches!(row.kind.as_str(), "question" | "approval")
            {
                rows.insert(row.id, row);
            }
        }
    }
    Ok(rows)
}

async fn filter_accessible(
    tx: &DatabaseTransaction,
    caller: &Caller,
    tenant_id: Uuid,
    candidates: HashMap<Uuid, CandidateEvent>,
    requests: HashMap<Uuid, request::Model>,
) -> Result<(
    HashMap<Uuid, (CandidateEvent, request::Model)>,
    HashMap<Uuid, InboxSpace>,
)> {
    let person_id = require_stored_id(caller.person_id())?;
    let mut scopes = Vec::new();
    for row in requests.values() {
        scopes.push(Scope::builder().kind(Record).id(row.id).build());
        if let Some(space_id) = row.space_id {
            scopes.push(Scope::builder().kind(Space).id(space_id).build());
        }
    }
    let tombstoned = tombstoned_ids(tx, &scopes).await?;
    let spaces = unique_ids(
        &requests
            .values()
            .filter_map(|row| row.space_id)
            .filter(|id| !tombstoned.contains(id))
            .collect::<Vec<_>>(),
    );
    let mut roles = HashMap::new();
    let mut places = HashMap::new();
    for chunk in spaces.chunks(READ_BATCH) {
        roles.extend(readable_space_roles(tx, caller, chunk).await?);
        places.extend(inbox_spaces(tx, tenant_id, person_id, Some(chunk)).await?);
    }
    let open = candidates
        .into_iter()
        .filter_map(|(event_id, event)| {
            let row = requests.get(&event.request_id)?.clone();
            if tombstoned.contains(&row.id) {
                return None;
            }
            if let Some(space_id) = row.space_id
                && (tombstoned.contains(&space_id)
                    || !roles.contains_key(&space_id)
                    || !places.contains_key(&space_id))
            {
                return None;
            }
            Some((event_id, (event, row)))
        })
        .collect();
    Ok((open, places))
}

async fn authorize_requests(
    tx: &DatabaseTransaction,
    caller: &Caller,
    policy: &dyn CallerPolicy,
    open: &mut HashMap<Uuid, (CandidateEvent, request::Model)>,
) -> Result<()> {
    let keys: BTreeSet<(Option<Uuid>, Uuid, Option<String>)> = open
        .values()
        .map(|(_, row)| (row.space_id, row.id, row.host_kind.clone()))
        .collect();
    if keys.is_empty() {
        return Ok(());
    }
    let targets: Vec<String> = keys
        .iter()
        .map(|(space, req, _)| space.unwrap_or(*req).to_string())
        .collect();
    let calls: Vec<CallContext<'_>> = keys
        .iter()
        .zip(&targets)
        .map(|((space, _, host_kind), target)| CallContext {
            caller,
            operation: CallOperation::Read("get_request"),
            target: if space.is_some() {
                CallTarget::Space(target)
            } else {
                CallTarget::Object(TargetKind::Request, target)
            },
            space: None,
            person_add: None,
            new_agent: false,
            host_kind: host_kind.as_deref(),
        })
        .collect();
    let allowances = policy.allow_batch(tx, &calls).await?;
    let allowed: HashSet<_> = keys
        .into_iter()
        .zip(allowances)
        .filter_map(|(key, allowance)| (allowance == Allowance::Allowed).then_some(key))
        .collect();
    open.retain(|_, (_, row)| allowed.contains(&(row.space_id, row.id, row.host_kind.clone())));
    Ok(())
}

async fn load_targets(
    tx: &DatabaseTransaction,
    tenant_id: Uuid,
    open: &HashMap<Uuid, (CandidateEvent, request::Model)>,
) -> Result<Option<ReadTargets>> {
    let Some(namespace) = namespace_slugs_in(tx, &[tenant_id])
        .await?
        .remove(&tenant_id)
    else {
        return Ok(None);
    };
    let mut task_ids = Vec::new();
    let mut goal_ids = Vec::new();
    let mut person_ids = Vec::new();
    let mut need_tenant_name = false;
    for (event, row) in open.values() {
        if row.host_target.is_none() {
            task_ids.extend(row.from_task_id);
        }
        goal_ids.extend(row.goal_id);
        person_ids.extend(decider_id(event, row));
        need_tenant_name |= row.space_id.is_none();
    }
    let record_ids = unique_ids(
        &task_ids
            .iter()
            .chain(&goal_ids)
            .chain(&person_ids)
            .copied()
            .collect::<Vec<_>>(),
    );
    let erased = erased_record_ids(tx, &record_ids).await?;
    let tasks = load_tasks(tx, tenant_id, &task_ids).await?;
    let goals = load_goals(tx, &goal_ids).await?;
    let people = load_people(tx, tenant_id, &person_ids, &erased.people).await?;
    let tenant_name = if need_tenant_name {
        tenant::Entity::find_by_id(tenant_id)
            .select_only()
            .column(tenant::Column::Name)
            .into_tuple::<String>()
            .one(tx)
            .await?
    } else {
        None
    };
    Ok(Some(ReadTargets {
        tasks,
        goals,
        people,
        erased_targets: erased.targets,
        tenant_name,
        namespace,
    }))
}

async fn load_tasks(
    tx: &DatabaseTransaction,
    tenant_id: Uuid,
    task_ids: &[Uuid],
) -> Result<HashMap<Uuid, (i64, String)>> {
    let mut out = HashMap::new();
    for chunk in unique_ids(task_ids).chunks(READ_BATCH) {
        let rows: Vec<(Uuid, i64, String)> = task::Entity::find()
            .select_only()
            .columns([task::Column::Id, task::Column::Number, task::Column::Title])
            .filter(task::Column::TenantId.eq(tenant_id))
            .filter(task::Column::Id.is_in(chunk.iter().copied()))
            .into_tuple()
            .all(tx)
            .await?;
        out.extend(rows.into_iter().map(|(id, num, title)| (id, (num, title))));
    }
    Ok(out)
}

async fn load_goals(
    tx: &DatabaseTransaction,
    goal_ids: &[Uuid],
) -> Result<HashMap<Uuid, (i64, String)>> {
    let ids = unique_ids(goal_ids);
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let goals = GoalRepository::builder()
        .connection(tx)
        .build()
        .by_ids(&ids)
        .await?;
    Ok(goals
        .into_iter()
        .map(|row| (row.id, (row.number, row.title)))
        .collect())
}

async fn load_people(
    tx: &DatabaseTransaction,
    tenant_id: Uuid,
    person_ids: &[Uuid],
    erased_records: &HashSet<Uuid>,
) -> Result<HashMap<Uuid, String>> {
    let mut out = HashMap::new();
    let live: Vec<Uuid> = unique_ids(person_ids)
        .into_iter()
        .filter(|id| !erased_records.contains(id))
        .collect();
    for chunk in live.chunks(READ_BATCH) {
        let rows: Vec<(Uuid, String)> = person::Entity::find()
            .select_only()
            .columns([person::Column::Id, person::Column::Name])
            .filter(person::Column::TenantId.eq(tenant_id))
            .filter(person::Column::Id.is_in(chunk.iter().copied()))
            .into_tuple()
            .all(tx)
            .await?;
        out.extend(rows);
    }
    Ok(out)
}

fn build_reads(
    (tenant_id, tenant_str, web_base): (Uuid, &str, &Url),
    open: HashMap<Uuid, (CandidateEvent, request::Model)>,
    places: &HashMap<Uuid, InboxSpace>,
    targets: &ReadTargets,
) -> HashMap<Uuid, DecisionNotificationRead> {
    open.into_iter()
        .map(|(event_id, (event, row))| {
            let decider = decider_id(&event, &row);
            let same_decision = row.decision_id == Some(event.decision_id);
            let decision = if same_decision {
                row.resolution_decision.clone()
            } else {
                decision_from_operation(&event.operation)
            };
            let words = same_decision
                .then(|| own_words(&row))
                .flatten()
                .filter(|text| !text.trim().is_empty());
            let decided_at = if same_decision {
                row.decided_at.map(|at| at.with_timezone(&Utc))
            } else {
                None
            }
            .or(Some(event.occurred_at));
            let (target_key, target_title) = resolve_target(&row, targets);
            let link = decision_link(&row, (&targets.namespace, tenant_str, web_base), places);
            let mut names = BTreeMap::new();
            if let Some(space_id) = row.space_id
                && let Some(place) = places.get(&space_id)
            {
                names.insert(space_id, place.name.clone());
            } else if let Some(name) = &targets.tenant_name {
                names.insert(tenant_id, name.clone());
            }
            if let Some(id) = decider
                && let Some(name) = targets.people.get(&id)
            {
                names.insert(id, name.clone());
            }
            (
                event_id,
                DecisionNotificationRead {
                    names,
                    decider_id: decider,
                    decision,
                    request_kind: request_wire_kind(&row).to_owned(),
                    target_key,
                    target_title,
                    words,
                    space_id: row.space_id,
                    decided_at,
                    link,
                },
            )
        })
        .collect()
}

fn decider_id(event: &CandidateEvent, row: &request::Model) -> Option<Uuid> {
    if row.decision_id == Some(event.decision_id) {
        row.decided_by.or(event.actor_person_id)
    } else {
        event.actor_person_id
    }
}

fn decision_from_operation(operation: &str) -> Option<String> {
    match operation {
        "AnswerRequest" => Some("answer_request".into()),
        "ApproveRequest" => Some("approve_request".into()),
        "DeclineRequest" => Some("decline_request".into()),
        _ => None,
    }
}

fn own_words(row: &request::Model) -> Option<String> {
    row.resolution_option_id
        .and_then(|id| option_label(row, &id.to_string()))
        .or_else(|| row.resolution_text.clone())
}

fn resolve_target(row: &request::Model, targets: &ReadTargets) -> (Option<String>, Option<String>) {
    if let Some(value) = &row.host_target {
        let title = serde_json::from_value::<HostTarget>(value.clone())
            .ok()
            .map(|target| target.title);
        return (None, title);
    }
    if let Some(id) = row.goal_id
        && let Some((number, title)) = targets.goals.get(&id)
    {
        let title = (!targets.erased_targets.contains(&id)).then(|| title.clone());
        return (Some(format_key(KeyKind::Goal, *number)), title);
    }
    if let Some(id) = row.from_task_id
        && let Some((number, title)) = targets.tasks.get(&id)
    {
        let title = (!row.from_task_deleted && !targets.erased_targets.contains(&id))
            .then(|| title.clone());
        return (Some(format_key(KeyKind::Task, *number)), title);
    }
    (None, None)
}

fn decision_link(
    row: &request::Model,
    (namespace, tenant_str, web_base): (&str, &str, &Url),
    places: &HashMap<Uuid, InboxSpace>,
) -> Option<Url> {
    match (row.space_id, row.number) {
        (Some(space_id), Some(number)) => {
            let place = places.get(&space_id)?;
            Url::parse(&format!(
                "{}/requests/{}",
                space_address(web_base.as_str(), namespace, &place.slug),
                format_key(KeyKind::Request, number)
            ))
            .ok()
        }
        (Some(_), None) => None,
        (None, _) => Url::parse(&inbox_with_request(
            &inbox_destination(web_base.as_str(), tenant_str),
            row.id,
        ))
        .ok(),
    }
}

async fn tombstoned_ids(tx: &DatabaseTransaction, scopes: &[Scope]) -> Result<HashSet<Uuid>> {
    let mut out = HashSet::new();
    for chunk in scopes.chunks(READ_BATCH) {
        for tombstone in covering_tombstones(tx, chunk).await? {
            out.insert(tombstone.scope.id);
        }
    }
    Ok(out)
}

async fn erased_record_ids(tx: &DatabaseTransaction, ids: &[Uuid]) -> Result<ErasedRecords> {
    let scopes: Vec<Scope> = ids
        .iter()
        .map(|&id| Scope::builder().kind(Record).id(id).build())
        .collect();
    let mut erased = ErasedRecords {
        targets: HashSet::new(),
        people: HashSet::new(),
    };
    for chunk in scopes.chunks(READ_BATCH) {
        for tombstone in covering_tombstones(tx, chunk).await? {
            if tombstone.cause != ErasureCause::Removal {
                erased.targets.insert(tombstone.scope.id);
            }
            if tombstone.cause != ErasureCause::Deletion {
                erased.people.insert(tombstone.scope.id);
            }
        }
    }
    Ok(erased)
}

fn unique_ids(ids: &[Uuid]) -> Vec<Uuid> {
    ids.iter()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}
