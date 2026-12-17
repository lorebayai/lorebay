use std::collections::{BTreeSet, HashMap, HashSet};

use chrono::{DateTime, Utc};
use lorebay_http::ApiTime;
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::{DatabaseTransaction, DbErr, Set};
use serde::Serialize;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::domain::stored::{require_stored_id, stored_time};
use crate::entity::{
    agent_arrival, agent_arrival_ack::Model as AckModel, space_agent_approval,
    space_knowledge_proposal, space_person_request, space_request_assignment, space_request_hold,
    space_task,
};
use crate::operation::OperationHandle;
use crate::repository::{
    AckSessionKey, AgentApprovalRepository, AgentArrivalRepository, KnowledgeProposalRepository,
    MemberRepository, PersonRequestRepository, RequestAssignmentRepository, RequestHoldRepository,
    SpaceSlugRepository, TaskRepository, WaitingAccess, WaitingRequestRepository,
};
use crate::{
    CallContext, CallOperation, CallTarget, Caller, LibraryState, RequestAudience, ServerWordsInput,
};

use super::agent_waiting::{
    allow_waiting_space_policy, readable_waiting_spaces, waiting_words_input,
};
use super::people::people_names;
use super::person_request_list::{RequestProjectionMode, project_requests_at};
use super::request_arrivals_format::{
    ArrivalLookups, format_answer, format_cancellation, format_handoff, format_readable_request,
    format_unreadable_request,
};
use super::request_decide::database_now;
use super::{PersonRequestError, PersonRequestListItem, PersonRequestPerson};

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ArrivalItem {
    pub id: String,
    pub kind: String,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub words: Option<String>,
    pub at: ApiTime,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waits_on: Option<PersonRequestPerson>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_kind: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub count: Option<u64>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ArrivalsList {
    pub items: Vec<ArrivalItem>,
}

#[derive(Clone, Debug)]
pub(crate) struct NewArrival {
    pub space_id: Option<Uuid>,
    pub agent_id: Option<Uuid>,
    pub person_id: Option<Uuid>,
    pub kind: &'static str,
    pub request_id: Option<Uuid>,
    pub task_id: Option<Uuid>,
    pub source_id: Option<Uuid>,
    pub actor_person_id: Option<Uuid>,
    pub target_sign_in_id: Option<Uuid>,
    pub target_session_key: Option<String>,
    pub created_at: DateTimeWithTimeZone,
}

impl NewArrival {
    pub(super) fn handoff(
        (space_id, agent_id): (Option<Uuid>, Uuid),
        request_id: Uuid,
        task_id: Option<Uuid>,
        assignment_id: Uuid,
        created_at: DateTimeWithTimeZone,
    ) -> Self {
        Self {
            space_id,
            agent_id: Some(agent_id),
            person_id: None,
            kind: "handoff",
            request_id: Some(request_id),
            task_id,
            source_id: Some(assignment_id),
            actor_person_id: None,
            target_sign_in_id: None,
            target_session_key: None,
            created_at,
        }
    }

    pub(super) fn answer(
        (space_id, agent_id): (Option<Uuid>, Uuid),
        (request_id, task_id): (Uuid, Option<Uuid>),
        source_id: Option<Uuid>,
        actor_person_id: Option<Uuid>,
        created_at: DateTimeWithTimeZone,
    ) -> Self {
        Self {
            space_id,
            agent_id: Some(agent_id),
            person_id: None,
            kind: "answer",
            request_id: Some(request_id),
            task_id,
            source_id,
            actor_person_id,
            target_sign_in_id: None,
            target_session_key: None,
            created_at,
        }
    }

    pub(super) fn cancellation(
        (space_id, agent_id): (Uuid, Uuid),
        task_id: Uuid,
        actor_person_id: Option<Uuid>,
        target_session: Option<(Uuid, String)>,
        created_at: DateTimeWithTimeZone,
    ) -> Self {
        let (target_sign_in_id, target_session_key) = match target_session {
            Some((sign_in, key)) => (Some(sign_in), Some(key)),
            None => (None, None),
        };
        Self {
            space_id: Some(space_id),
            agent_id: Some(agent_id),
            person_id: None,
            kind: "cancellation",
            request_id: None,
            task_id: Some(task_id),
            source_id: None,
            actor_person_id,
            target_sign_in_id,
            target_session_key,
            created_at,
        }
    }

    pub(super) fn request(
        space_id: Option<Uuid>,
        person_id: Uuid,
        request_id: Uuid,
        task_id: Option<Uuid>,
        created_at: DateTimeWithTimeZone,
    ) -> Self {
        Self {
            space_id,
            agent_id: None,
            person_id: Some(person_id),
            kind: "request",
            request_id: Some(request_id),
            task_id,
            source_id: None,
            actor_person_id: None,
            target_sign_in_id: None,
            target_session_key: None,
            created_at,
        }
    }
}

/// Lists arrivals strictly after `seen` (or the session's stored watermark) without advancing the watermark past returned items.
pub async fn list_arrivals(
    state: &LibraryState,
    caller: &Caller,
    seen: Option<&str>,
) -> Result<ArrivalsList, PersonRequestError> {
    let seen = seen.map(parse_seen_uuid).transpose()?;
    read_arrivals_session(state, caller, ArrivalDelivery::SeenOnly(seen)).await
}

/// Reads and immediately acknowledges arrivals for an ordinary MCP tool response.
pub async fn deliver_ordinary_arrivals(
    state: &LibraryState,
    caller: &Caller,
) -> Result<ArrivalsList, PersonRequestError> {
    read_arrivals_session(state, caller, ArrivalDelivery::Ordinary).await
}

/// Records the Part 4 snapshot floor for `get_session_start` without advancing `seen_seq` on an existing session.
pub async fn record_session_start_floor(
    state: &LibraryState,
    caller: &Caller,
    floor_seq: i64,
) -> Result<(), PersonRequestError> {
    write_session_ack(state, caller, SessionAckInit::RequestFloor(floor_seq)).await
}

/// Initializes arrival tracking for a session if no watermark row exists yet, without advancing an existing row's floor.
pub async fn ensure_session_arrivals(
    state: &LibraryState,
    caller: &Caller,
    floor_seq: Option<i64>,
) -> Result<(), PersonRequestError> {
    write_session_ack(state, caller, SessionAckInit::Ensure(floor_seq)).await
}

enum SessionAckInit {
    Ensure(Option<i64>),
    RequestFloor(i64),
}

async fn write_session_ack(
    state: &LibraryState,
    caller: &Caller,
    init: SessionAckInit,
) -> Result<(), PersonRequestError> {
    let agent_str = caller.agent()?.to_owned();
    let agent_id = require_stored_id(&agent_str)?;
    let tenant_id = require_stored_id(&caller.tenant_id)?;
    let now = stored_time(state.now_millis()?)?;
    state
        .run_write(async |write| {
            write.begin_server_operation()?;
            super::space_access::check_active_person(write.handle(), caller).await?;
            let (sign_in_id, session_key) = ack_session_pair(caller, agent_id, &agent_str);
            let key = AckSessionKey::builder()
                .tenant_id(tenant_id)
                .agent_id(agent_id)
                .sign_in_id(sign_in_id)
                .session_key(session_key)
                .build();
            let repo = AgentArrivalRepository::builder()
                .connection(write.transaction())
                .build();
            match init {
                SessionAckInit::RequestFloor(floor_seq) => {
                    repo.upsert_request_floor(key, floor_seq, now).await?;
                }
                SessionAckInit::Ensure(floor_seq) => {
                    repo.ensure_and_lock_ack_at(key, floor_seq, now).await?;
                }
            }
            write.finish_without_record();
            Ok::<_, PersonRequestError>(())
        })
        .await
}

#[derive(Clone, Copy)]
enum ArrivalDelivery {
    Ordinary,
    SeenOnly(Option<Uuid>),
}

struct RenderedArrivals {
    items: Vec<ArrivalItem>,
    max_seq: Option<i64>,
}

struct ArrivalContext {
    agent_id: Uuid,
    person_id: Uuid,
    audience: RequestAudience,
    now: DateTime<Utc>,
    words_input: ServerWordsInput,
    allowed_agent_spaces: HashSet<Uuid>,
    join_answer_spaces: HashSet<Uuid>,
    eligible_sponsor_spaces: HashSet<Uuid>,
    readable_waiting_spaces: HashSet<Uuid>,
}

struct LoadedLookups {
    names: HashMap<String, String>,
    space_slugs: HashMap<Uuid, String>,
    tasks: HashMap<Uuid, space_task::Model>,
    requests: HashMap<Uuid, space_person_request::Model>,
    assignments: HashMap<Uuid, space_request_assignment::Model>,
    proposals: HashMap<Uuid, Vec<space_knowledge_proposal::Model>>,
    holds: Vec<space_request_hold::Model>,
    pending_approvals: HashSet<Uuid>,
    projected_requests: HashMap<Uuid, PersonRequestListItem>,
}

async fn read_arrivals_session(
    state: &LibraryState,
    caller: &Caller,
    delivery: ArrivalDelivery,
) -> Result<ArrivalsList, PersonRequestError> {
    let agent_str = caller.agent()?.to_owned();
    let agent_id = require_stored_id(&agent_str)?;
    let tenant_id = require_stored_id(&caller.tenant_id)?;
    let person_id = require_stored_id(caller.person_id())?;
    state
        .run_write(async |write| {
            write.begin_server_operation()?;
            super::space_access::check_active_person(write.handle(), caller).await?;
            allow_arrivals_call(state, write.transaction(), caller).await?;
            let now_tz = stored_time(state.now_millis()?)?;
            let repo = AgentArrivalRepository::builder()
                .connection(write.transaction())
                .build();
            let mut ack =
                load_session_ack(&repo, caller, (&agent_str, tenant_id, agent_id), now_tz).await?;
            if let ArrivalDelivery::SeenOnly(Some(seen_id)) = delivery {
                ack = apply_seen_ack(
                    (&repo, caller),
                    (&agent_str, tenant_id, agent_id, person_id),
                    seen_id,
                    ack,
                    now_tz,
                )
                .await?;
            }
            let rows = repo
                .list_after(
                    tenant_id,
                    agent_id,
                    person_id,
                    (ack.seen_seq, ack.request_floor_seq),
                )
                .await?;
            let rendered =
                render_rows(state, write.handle(), caller, (agent_id, person_id), rows).await?;
            if matches!(delivery, ArrivalDelivery::Ordinary)
                && let Some(max_seq) = rendered.max_seq
                && max_seq > ack.seen_seq
            {
                let ack = repo.advance_ack(ack, max_seq, now_tz).await?;
                acknowledge_session_arrivals(
                    &repo,
                    caller,
                    (&agent_str, tenant_id, agent_id),
                    ack.seen_seq,
                )
                .await?;
            }
            write.finish_without_record();
            Ok(ArrivalsList {
                items: rendered.items,
            })
        })
        .await
}

async fn load_session_ack(
    repo: &AgentArrivalRepository<'_, DatabaseTransaction>,
    caller: &Caller,
    (agent_str, tenant_id, agent_id): (&str, Uuid, Uuid),
    now_tz: DateTimeWithTimeZone,
) -> Result<AckModel, DbErr> {
    let session = ack_session_pair(caller, agent_id, agent_str);
    let ack_key = AckSessionKey::builder()
        .tenant_id(tenant_id)
        .agent_id(agent_id)
        .sign_in_id(session.0)
        .session_key(session.1)
        .build();
    repo.ensure_and_lock_ack(ack_key, now_tz).await
}

async fn allow_arrivals_call(
    state: &LibraryState,
    transaction: &DatabaseTransaction,
    caller: &Caller,
) -> Result<(), PersonRequestError> {
    state
        .allow_call(
            transaction,
            &CallContext {
                caller,
                operation: CallOperation::Read("list_arrivals"),
                target: CallTarget::None,
                person_add: None,
                new_agent: false,
            },
        )
        .await?
        .map_err(PersonRequestError::Caller)
}

async fn apply_seen_ack(
    (repo, caller): (&AgentArrivalRepository<'_, DatabaseTransaction>, &Caller),
    (agent_str, tenant_id, agent_id, person_id): (&str, Uuid, Uuid, Uuid),
    seen_id: Uuid,
    ack: AckModel,
    now_tz: DateTimeWithTimeZone,
) -> Result<AckModel, DbErr> {
    let Some(seen_row) = repo
        .by_id_in_tenant(tenant_id, seen_id, agent_id, person_id)
        .await?
    else {
        return Ok(ack);
    };
    if seen_row.seq <= ack.seen_seq {
        return Ok(ack);
    }
    let updated = repo.advance_ack(ack, seen_row.seq, now_tz).await?;
    acknowledge_session_arrivals(
        repo,
        caller,
        (agent_str, tenant_id, agent_id),
        updated.seen_seq,
    )
    .await?;
    Ok(updated)
}

async fn acknowledge_session_arrivals(
    repo: &AgentArrivalRepository<'_, DatabaseTransaction>,
    caller: &Caller,
    (agent_str, tenant_id, agent_id): (&str, Uuid, Uuid),
    max_seq: i64,
) -> Result<(), DbErr> {
    let session = ack_session_pair(caller, agent_id, agent_str);
    repo.mark_acknowledged_for_session(tenant_id, agent_id, session, max_seq)
        .await?;
    Ok(())
}

async fn render_rows(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    (agent_id, person_id): (Uuid, Uuid),
    rows: Vec<agent_arrival::Model>,
) -> Result<RenderedArrivals, PersonRequestError> {
    if rows.is_empty() {
        return Ok(RenderedArrivals {
            items: Vec::new(),
            max_seq: None,
        });
    }
    let context = load_context(state, handle, caller, (agent_id, person_id), &rows).await?;
    let mut lookups = load_lookups(handle, caller, &context, &rows).await?;
    let filtered = filter_rows(caller, &context, &lookups, rows);
    if filtered.is_empty() {
        return Ok(RenderedArrivals {
            items: Vec::new(),
            max_seq: None,
        });
    }
    lookups.projected_requests = load_projected_requests(
        state,
        handle,
        caller,
        (&context, &filtered, &lookups.requests),
    )
    .await?;
    assemble_items(&context, &lookups, filtered)
}

async fn load_context(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    (agent_id, person_id): (Uuid, Uuid),
    rows: &[agent_arrival::Model],
) -> Result<ArrivalContext, PersonRequestError> {
    let tx = handle.transaction();
    let now = database_now(tx).await?;
    let audience = state.request_audience(tx, caller).await?;
    let agent_name = caller
        .agent
        .as_ref()
        .map_or("", |agent| agent.name.as_str());
    let words_input = waiting_words_input(state.settings(), tx, caller, agent_name).await?;
    let space_ids: Vec<Uuid> = rows
        .iter()
        .filter_map(|row| row.space_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let (allowed_agent_spaces, join_answer_spaces) =
        load_agent_arrival_spaces(state, tx, caller, (agent_id, person_id), &space_ids).await?;
    let eligible = WaitingRequestRepository::builder()
        .now(now)
        .connection(tx)
        .tenant(caller.tenant_id.as_str())
        .person(caller.person_id())
        .access(WaitingAccess::EligibleSponsor)
        .build()
        .sponsor_spaces()
        .await?;
    let readable = readable_waiting_spaces(state, tx, caller, "list_arrivals", &eligible).await?;
    Ok(ArrivalContext {
        agent_id,
        person_id,
        audience,
        now,
        words_input,
        allowed_agent_spaces,
        join_answer_spaces,
        eligible_sponsor_spaces: eligible.into_iter().collect(),
        readable_waiting_spaces: readable.into_iter().collect(),
    })
}

async fn load_agent_arrival_spaces(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    caller: &Caller,
    (agent_id, person_id): (Uuid, Uuid),
    space_ids: &[Uuid],
) -> Result<(HashSet<Uuid>, HashSet<Uuid>), PersonRequestError> {
    if space_ids.is_empty() {
        return Ok((HashSet::new(), HashSet::new()));
    }
    let memberships = MemberRepository::builder()
        .connection(tx)
        .build()
        .agent_memberships(agent_id, space_ids)
        .await?;
    let mut allowed = HashSet::new();
    let mut join_answer = HashSet::new();
    for membership in memberships {
        if membership.account_id != person_id {
            continue;
        }
        let active = membership.state == "active";
        let join_eligible = active || matches!(membership.state.as_str(), "pending" | "declined");
        if !join_eligible
            || !allow_waiting_space_policy(state, tx, caller, "list_arrivals", membership.space_id)
                .await?
        {
            continue;
        }
        join_answer.insert(membership.space_id);
        if active {
            allowed.insert(membership.space_id);
        }
    }
    Ok((allowed, join_answer))
}

async fn load_lookups(
    handle: OperationHandle<'_>,
    caller: &Caller,
    context: &ArrivalContext,
    rows: &[agent_arrival::Model],
) -> Result<LoadedLookups, PersonRequestError> {
    let tx = handle.transaction();
    let request_ids: Vec<Uuid> = rows
        .iter()
        .filter_map(|row| row.request_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let requests: HashMap<Uuid, space_person_request::Model> = PersonRequestRepository::builder()
        .connection(tx)
        .build()
        .by_ids(&request_ids)
        .await?
        .into_iter()
        .map(|row| (row.id, row))
        .collect();
    let tasks = load_tasks(tx, rows, &requests).await?;
    let assignments = load_latest_assignments(tx, rows, &requests).await?;
    let proposals = load_proposals_by_request(tx, rows, &requests).await?;
    let holds = load_holds(tx, &request_ids).await?;
    let pending_approvals = load_pending_approvals(tx, context.person_id, rows, &requests).await?;
    let space_slugs = load_space_slugs(tx, rows, &requests, &tasks).await?;
    let names = load_people_names(
        tx,
        &caller.tenant_id,
        rows,
        (&requests, &tasks, &assignments, &proposals),
    )
    .await?;
    Ok(LoadedLookups {
        names,
        space_slugs,
        tasks,
        requests,
        assignments,
        proposals,
        holds,
        pending_approvals,
        projected_requests: HashMap::new(),
    })
}

async fn load_tasks(
    tx: &DatabaseTransaction,
    rows: &[agent_arrival::Model],
    requests: &HashMap<Uuid, space_person_request::Model>,
) -> Result<HashMap<Uuid, space_task::Model>, DbErr> {
    let task_ids: Vec<Uuid> = rows
        .iter()
        .filter_map(|row| row.task_id)
        .chain(requests.values().filter_map(|row| row.from_task_id))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    Ok(TaskRepository::builder()
        .connection(tx)
        .build()
        .by_ids(&task_ids)
        .await?
        .into_iter()
        .map(|row| (row.id, row))
        .collect())
}

async fn load_holds(
    tx: &DatabaseTransaction,
    request_ids: &[Uuid],
) -> Result<Vec<space_request_hold::Model>, DbErr> {
    if request_ids.is_empty() {
        return Ok(Vec::new());
    }
    RequestHoldRepository::builder()
        .connection(tx)
        .build()
        .for_requests(request_ids)
        .await
}

async fn load_projected_requests(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    (context, rows, requests): (
        &ArrivalContext,
        &[agent_arrival::Model],
        &HashMap<Uuid, space_person_request::Model>,
    ),
) -> Result<HashMap<Uuid, PersonRequestListItem>, PersonRequestError> {
    let readable_rows: Vec<_> = rows
        .iter()
        .filter(|row| row.kind == "request")
        .filter_map(|row| row.request_id.and_then(|id| requests.get(&id)))
        .filter(|req| {
            req.space_id
                .is_some_and(|sid| context.readable_waiting_spaces.contains(&sid))
        })
        .cloned()
        .collect();
    if readable_rows.is_empty() {
        return Ok(HashMap::new());
    }
    Ok(project_requests_at(
        (handle, &state.settings().request_kinds),
        &caller.tenant_id,
        Some(caller),
        &readable_rows,
        (RequestProjectionMode::Summary, context.now),
    )
    .await?
    .into_iter()
    .filter_map(|item| Uuid::parse_str(&item.id).ok().map(|id| (id, item)))
    .collect())
}

async fn load_latest_assignments(
    tx: &DatabaseTransaction,
    rows: &[agent_arrival::Model],
    requests: &HashMap<Uuid, space_person_request::Model>,
) -> Result<HashMap<Uuid, space_request_assignment::Model>, DbErr> {
    let ids: Vec<Uuid> = rows
        .iter()
        .filter(|row| row.kind == "handoff")
        .filter_map(|row| row.request_id)
        .filter(|id| requests.contains_key(id))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let list = RequestAssignmentRepository::builder()
        .connection(tx)
        .build()
        .for_requests(&ids)
        .await?;
    let mut latest = HashMap::new();
    for item in list {
        latest.insert(item.request_id, item);
    }
    Ok(latest)
}

async fn load_proposals_by_request(
    tx: &DatabaseTransaction,
    rows: &[agent_arrival::Model],
    requests: &HashMap<Uuid, space_person_request::Model>,
) -> Result<HashMap<Uuid, Vec<space_knowledge_proposal::Model>>, DbErr> {
    let ids: Vec<Uuid> = rows
        .iter()
        .filter(|row| row.kind == "answer")
        .filter_map(|row| row.request_id)
        .filter(|id| {
            requests
                .get(id)
                .is_some_and(|request| request.kind == "knowledge")
        })
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let children = KnowledgeProposalRepository::builder()
        .connection(tx)
        .build()
        .children(&ids)
        .await?;
    let mut map: HashMap<Uuid, Vec<space_knowledge_proposal::Model>> = HashMap::new();
    for (child, _) in children {
        map.entry(child.request_id).or_default().push(child);
    }
    Ok(map)
}

async fn load_pending_approvals(
    tx: &DatabaseTransaction,
    person_id: Uuid,
    rows: &[agent_arrival::Model],
    requests: &HashMap<Uuid, space_person_request::Model>,
) -> Result<HashSet<Uuid>, DbErr> {
    let join_ids: Vec<Uuid> = rows
        .iter()
        .filter(|row| row.kind == "request")
        .filter_map(|row| row.request_id)
        .filter(|id| {
            requests
                .get(id)
                .is_some_and(|request| request.kind == "agent_join")
        })
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if join_ids.is_empty() {
        return Ok(HashSet::new());
    }
    let approvals: Vec<space_agent_approval::Model> = AgentApprovalRepository::builder()
        .connection(tx)
        .build()
        .for_requests(&join_ids)
        .await?;
    Ok(approvals
        .into_iter()
        .filter(|approval| approval.person_id == person_id && approval.state == "pending")
        .map(|approval| approval.request_id)
        .collect())
}

async fn load_space_slugs(
    tx: &DatabaseTransaction,
    rows: &[agent_arrival::Model],
    requests: &HashMap<Uuid, space_person_request::Model>,
    tasks: &HashMap<Uuid, space_task::Model>,
) -> Result<HashMap<Uuid, String>, DbErr> {
    let ids: Vec<Uuid> = rows
        .iter()
        .filter_map(|row| row.space_id)
        .chain(requests.values().filter_map(|req| req.space_id))
        .chain(tasks.values().map(|task| task.space_id))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    Ok(SpaceSlugRepository::builder()
        .connection(tx)
        .build()
        .current_of(&ids)
        .await?
        .into_iter()
        .map(|slug| (slug.space_id, slug.slug))
        .collect())
}

type PeopleSources<'a> = (
    &'a HashMap<Uuid, space_person_request::Model>,
    &'a HashMap<Uuid, space_task::Model>,
    &'a HashMap<Uuid, space_request_assignment::Model>,
    &'a HashMap<Uuid, Vec<space_knowledge_proposal::Model>>,
);

async fn load_people_names(
    tx: &DatabaseTransaction,
    tenant_id: &str,
    rows: &[agent_arrival::Model],
    (requests, tasks, assignments, proposals): PeopleSources<'_>,
) -> Result<HashMap<String, String>, DbErr> {
    let mut ids = BTreeSet::new();
    for row in rows {
        ids.extend(row.actor_person_id);
    }
    for req in requests.values() {
        ids.extend(req.decided_by);
    }
    for task in tasks.values() {
        ids.extend(task.state_changed_by);
    }
    for assignment in assignments.values() {
        ids.extend(
            [assignment.from_person_id, assignment.to_person_id]
                .into_iter()
                .flatten(),
        );
    }
    for list in proposals.values() {
        for proposal in list {
            ids.extend(proposal.decided_by);
        }
    }
    let id_strings: Vec<String> = ids.into_iter().map(|id| id.to_string()).collect();
    people_names(tx, tenant_id, &id_strings).await
}

fn filter_rows(
    caller: &Caller,
    context: &ArrivalContext,
    lookups: &LoadedLookups,
    rows: Vec<agent_arrival::Model>,
) -> Vec<agent_arrival::Model> {
    let mut latest_request_seq: HashMap<Uuid, i64> = HashMap::new();
    for row in &rows {
        if row.kind == "request"
            && let Some(request_id) = row.request_id
        {
            latest_request_seq.insert(request_id, row.seq);
        }
    }
    rows.into_iter()
        .filter(|row| row_reaches_caller(caller, context, lookups, row, &latest_request_seq))
        .collect()
}

fn row_reaches_caller(
    caller: &Caller,
    context: &ArrivalContext,
    lookups: &LoadedLookups,
    row: &agent_arrival::Model,
    latest_request_seq: &HashMap<Uuid, i64>,
) -> bool {
    if row.kind == "request" {
        return request_row_reaches_caller(context, lookups, row, latest_request_seq);
    }
    if row
        .space_id
        .is_some_and(|space| !space_reaches_non_request(context, lookups, row, space))
    {
        return false;
    }
    match row.kind.as_str() {
        "handoff" => handoff_reaches_caller(caller, lookups, row),
        "answer" => answer_reaches_caller(caller, lookups, row),
        "cancellation" => cancellation_reaches_caller(caller, lookups, row),
        _ => false,
    }
}

fn space_reaches_non_request(
    context: &ArrivalContext,
    lookups: &LoadedLookups,
    row: &agent_arrival::Model,
    space: Uuid,
) -> bool {
    if context.allowed_agent_spaces.contains(&space) {
        return true;
    }
    row.kind == "answer"
        && row.agent_id == Some(context.agent_id)
        && row
            .request_id
            .and_then(|id| lookups.requests.get(&id))
            .is_some_and(|req| req.kind == "agent_join")
        && context.join_answer_spaces.contains(&space)
}

fn handoff_reaches_caller(
    caller: &Caller,
    lookups: &LoadedLookups,
    row: &agent_arrival::Model,
) -> bool {
    let Some(req) = row.request_id.and_then(|id| lookups.requests.get(&id)) else {
        return false;
    };
    if req.status != "pending" {
        return false;
    }
    let Some(assignment) = lookups.assignments.get(&req.id) else {
        return false;
    };
    if row.source_id.is_some_and(|source| source != assignment.id) {
        return false;
    }
    let task = row
        .task_id
        .or(req.from_task_id)
        .and_then(|id| lookups.tasks.get(&id));
    arrival_reaches_session(task, caller)
}

fn answer_reaches_caller(
    caller: &Caller,
    lookups: &LoadedLookups,
    row: &agent_arrival::Model,
) -> bool {
    let Some(req) = row.request_id.and_then(|id| lookups.requests.get(&id)) else {
        return false;
    };
    let task = row
        .task_id
        .or(req.from_task_id)
        .and_then(|id| lookups.tasks.get(&id));
    arrival_reaches_session(task, caller)
}

fn cancellation_reaches_caller(
    caller: &Caller,
    lookups: &LoadedLookups,
    row: &agent_arrival::Model,
) -> bool {
    let Some(task_id) = row.task_id else {
        return false;
    };
    if !lookups.tasks.contains_key(&task_id) {
        return false;
    }
    match (row.target_sign_in_id, row.target_session_key.as_deref()) {
        (Some(sign_in), Some(key)) => caller.holding_session() == Some((sign_in, key)),
        _ => true,
    }
}

fn request_row_reaches_caller(
    context: &ArrivalContext,
    lookups: &LoadedLookups,
    row: &agent_arrival::Model,
    latest_request_seq: &HashMap<Uuid, i64>,
) -> bool {
    let Some(req_id) = row.request_id else {
        return false;
    };
    if latest_request_seq.get(&req_id) != Some(&row.seq) {
        return false;
    }
    let Some(req) = lookups.requests.get(&req_id) else {
        return false;
    };
    if req.requester_agent_id == Some(context.agent_id)
        || req.status != "pending"
        || is_hold_expired(req, &lookups.holds, context.now)
    {
        return false;
    }
    let waiting_on_person = req.waits_on == Some(context.person_id)
        || (req.kind == "agent_join" && lookups.pending_approvals.contains(&req.id));
    if !waiting_on_person {
        return false;
    }
    req.space_id.is_none_or(|space_id| {
        context.eligible_sponsor_spaces.contains(&space_id)
            || lookups.pending_approvals.contains(&req.id)
    })
}

fn is_hold_expired(
    req: &space_person_request::Model,
    holds: &[space_request_hold::Model],
    now: DateTime<Utc>,
) -> bool {
    req.host_kind.is_none()
        && holds.iter().any(|hold| {
            hold.request_id == req.id && hold.state == "held" && hold.deadline_at <= now
        })
}

fn assemble_items(
    context: &ArrivalContext,
    lookups: &LoadedLookups,
    filtered: Vec<agent_arrival::Model>,
) -> Result<RenderedArrivals, PersonRequestError> {
    let format_lookups = ArrivalLookups {
        names: &lookups.names,
        space_slugs: &lookups.space_slugs,
        tasks: &lookups.tasks,
        requests: &lookups.requests,
        assignments: &lookups.assignments,
        proposals: &lookups.proposals,
        words_input: &context.words_input,
        audience: context.audience,
    };
    let mut unreadable_count = 0_u64;
    let mut last_unreadable: Option<agent_arrival::Model> = None;
    let mut ordered: Vec<(i64, ArrivalItem)> = Vec::new();
    for row in filtered {
        if row.kind == "request" {
            if let Some((seq, item)) = render_request_row(context, lookups, &row) {
                ordered.push((seq, item));
            } else {
                unreadable_count += 1;
                last_unreadable = Some(row);
            }
            continue;
        }
        if let Some(item) = render_agent_row(&row, &format_lookups)? {
            ordered.push((row.seq, item));
        }
    }
    if let Some(last) = last_unreadable {
        ordered.push((last.seq, format_unreadable_request(&last, unreadable_count)));
    }
    ordered.sort_by_key(|(seq, _)| *seq);
    let max_seq = ordered.last().map(|(seq, _)| *seq);
    let items = ordered.into_iter().map(|(_, item)| item).collect();
    Ok(RenderedArrivals { items, max_seq })
}

fn render_request_row(
    context: &ArrivalContext,
    lookups: &LoadedLookups,
    row: &agent_arrival::Model,
) -> Option<(i64, ArrivalItem)> {
    let req_id = row.request_id?;
    let is_readable = lookups
        .requests
        .get(&req_id)
        .and_then(|req| req.space_id)
        .is_some_and(|sid| context.readable_waiting_spaces.contains(&sid));
    if !is_readable {
        return None;
    }
    let projected = lookups.projected_requests.get(&req_id)?;
    let item = format_readable_request(
        row,
        projected.clone(),
        &context.words_input,
        context.audience,
    );
    Some((row.seq, item))
}

fn render_agent_row(
    row: &agent_arrival::Model,
    lookups: &ArrivalLookups<'_>,
) -> Result<Option<ArrivalItem>, PersonRequestError> {
    match row.kind.as_str() {
        "handoff" => format_handoff(row, lookups),
        "answer" => Ok(format_answer(row, lookups)),
        "cancellation" => Ok(format_cancellation(row, lookups)),
        _ => Ok(None),
    }
}

fn arrival_reaches_session(task: Option<&space_task::Model>, caller: &Caller) -> bool {
    let Some(task) = task else {
        return true;
    };
    if task.holder.is_some() && task.holder == caller.agent_id() {
        return task
            .holding_sign_in_id
            .zip(task.holding_session_key.as_deref())
            == caller.holding_session();
    }
    task.holder.is_some() || matches!(task.state.as_str(), "done" | "failed" | "canceled")
}

fn parse_seen_uuid(raw: &str) -> Result<Uuid, PersonRequestError> {
    let parsed = Uuid::parse_str(raw)
        .ok()
        .filter(|id| raw.len() == 36 && id.hyphenated().to_string().eq_ignore_ascii_case(raw));
    parsed.ok_or_else(|| PersonRequestError::Validation {
        field: "seen",
        detail: "Send an arrival ID this call returned.".into(),
    })
}

fn ack_session_pair<'a>(caller: &'a Caller, agent_id: Uuid, agent_str: &'a str) -> (Uuid, &'a str) {
    caller.holding_session().unwrap_or_else(|| {
        (
            agent_id,
            caller.agent_session_key.as_deref().unwrap_or(agent_str),
        )
    })
}

pub(crate) fn arrival_active_model(
    tenant_id: Uuid,
    seq: i64,
    item: NewArrival,
) -> agent_arrival::ActiveModel {
    agent_arrival::ActiveModel {
        id: Set(Uuid::now_v7()),
        tenant_id: Set(tenant_id),
        seq: Set(seq),
        space_id: Set(item.space_id),
        agent_id: Set(item.agent_id),
        person_id: Set(item.person_id),
        kind: Set(item.kind.to_owned()),
        request_id: Set(item.request_id),
        task_id: Set(item.task_id),
        source_id: Set(item.source_id),
        actor_person_id: Set(item.actor_person_id),
        version: Set(None),
        target_sign_in_id: Set(item.target_sign_in_id),
        target_session_key: Set(item.target_session_key),
        acknowledged: Set(false),
        created_at: Set(item.created_at),
    }
}

pub(crate) fn restamp_active_model(
    row: agent_arrival::Model,
    seq: i64,
) -> agent_arrival::ActiveModel {
    agent_arrival::ActiveModel {
        id: Set(Uuid::now_v7()),
        tenant_id: Set(row.tenant_id),
        seq: Set(seq),
        space_id: Set(row.space_id),
        agent_id: Set(row.agent_id),
        person_id: Set(row.person_id),
        kind: Set(row.kind),
        request_id: Set(row.request_id),
        task_id: Set(row.task_id),
        source_id: Set(row.source_id),
        actor_person_id: Set(row.actor_person_id),
        version: Set(row.version),
        target_sign_in_id: Set(row.target_sign_in_id),
        target_session_key: Set(row.target_session_key),
        acknowledged: Set(false),
        created_at: Set(row.created_at),
    }
}
