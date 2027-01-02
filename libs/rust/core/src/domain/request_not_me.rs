use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::slice::from_ref;

use chrono::{DateTime, Utc};
use futures_util::FutureExt;
use lorebay_http::ApiTime;
use lorebay_messages::{Message, TimeStyle, Value, message};
use sea_orm::{ActiveModelTrait, ConnectionTrait, DbErr, IntoActiveModel};
use serde::Serialize;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::goals::{not_me_ack, not_me_goal};
use super::id::encode_task_id;
use super::key::{KeyKind, format_key};
use super::people::people_names;
use super::person_requests::unknown_request;
use super::request_arrivals::{queue_taken_back, queue_withdrawal};
use super::request_decide::{
    HoldAction, HoldKind, insert_hold, lock_decision_target, named_request,
    settle_or_take_back_hold,
};
use super::request_relays::{RelayAct, RelayTarget, relay_context, relay_gate, relay_words};
use super::short_links::request_short_link;
use super::task_leases::{DueVoids, reconcile_request_at, reopened_wait_start};
use super::task_offers::taker;
use super::{PersonRequestError, PersonRequestPerson, PersonRequestTarget, RequestHold};
use crate::domain::stored::{require_stored_id, stored_id, stored_time};
use crate::entity::{
    space_knowledge as entry, space_knowledge_proposal as proposal, space_person,
    space_person_request as request, space_request_hold, space_request_relay as relay, space_task,
    space_task_result as task_result,
};
use crate::messages;
use crate::operation::object_refs;
use crate::repository::{
    KnowledgeMarkRepository, KnowledgeProposalRepository, KnowledgeVersionRepository,
    MemberRepository, PersonRepository, PersonRequestRepository, RequestHoldRepository,
    RequestRelayRepository, ResolvedPick, TaskRepository, TaskResultRepository,
    TaskVerdictRepository, TenantRepository,
};
use crate::repository::{KnowledgeRepository, RESULT_BATCH, SpaceRepository};
use crate::{CallTarget, LibrarySettings, RelaySignIn, TargetKind, WriteOperation};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum DecisionTarget {
    Knowledge {
        entry_id: Uuid,
        version: i64,
    },
    KnowledgeMark {
        mark_id: Uuid,
    },
    Request {
        request_id: Uuid,
        decision_id: Uuid,
    },
    /// The task's internal row UUID and the verdict UUID returned in review history.
    Task {
        task_id: Uuid,
        decision_id: Uuid,
    },
}

#[derive(Clone, Debug)]
pub enum NotMeRead {
    Hidden,
    NotFound,
    State(Box<NotMe>),
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct NotMe {
    pub state: String,
    pub operation: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request: Option<Box<NotMeRequest>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decision: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entry: Option<Box<NotMeEntry>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task: Option<Box<NotMeTask>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mark: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub voided_by: Option<PersonRequestPerson>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hold: Option<Box<RequestHold>>,
}

pub(super) fn not_me_command(namespace: Uuid, space: Uuid, state: &NotMe) -> Option<String> {
    if state.state != "available" {
        return None;
    }
    let (kind, id, flag, selector) = match state.operation.as_str() {
        "not_me_request" => (
            "request",
            &state.request.as_ref()?.id,
            "decision",
            state.decision.clone()?,
        ),
        "not_me_task" => (
            "task",
            &state.task.as_ref()?.task_id,
            "decision",
            state.decision.clone()?,
        ),
        "not_me_knowledge" => {
            let (flag, selector) = match &state.mark {
                Some(mark) => ("mark", mark.clone()),
                None => ("version", state.version?.to_string()),
            };
            ("knowledge", &state.entry.as_ref()?.id, flag, selector)
        }
        _ => return None,
    };
    Some(format!(
        "lorebay {kind} not-me {id} --{flag} {selector} --space {namespace}/{space}"
    ))
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct NotMeRequest {
    pub id: String,
    pub key: String,
    pub short_link: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct NotMeEntry {
    pub id: String,
    pub key: String,
    pub short_link: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct NotMeTask {
    pub task_id: String,
    pub key: String,
}

const APPROVE_KNOWLEDGE: &str = "approve_knowledge";
const DECLINE_KNOWLEDGE: &str = "decline_knowledge";

/// The tasks, results and agents that decide whether anybody still waits on a request.
struct Askers {
    tasks: HashMap<Uuid, space_task::Model>,
    results: HashMap<Uuid, task_result::Model>,
    /// Agents that may still work, by space.
    agents: HashSet<(Uuid, Uuid)>,
}

impl Askers {
    /// Nobody waits for a new answer: the asking agent may no longer work in the space, or its task
    /// no longer waits on this result. A Not me then closes the request instead of reopening it.
    fn gone(&self, row: &request::Model) -> bool {
        // Offers close on Not me whoever waits.
        if row.take_option_id.is_some() {
            return false;
        }
        // Only a Question or Approval waits on its asker; `askers` loads nothing for other kinds.
        if !matches!(row.kind.as_str(), "question" | "approval") {
            return false;
        }
        let dismissed_question =
            row.kind == "question" && row.resolution_decision.as_deref() == Some("decline_request");
        if row.from_task_deleted {
            if !dismissed_question {
                return true;
            }
        } else if let Some(task) = row.from_task_id {
            let task = self.tasks.get(&task);
            let after_ending = row.kind == "question"
                && task.is_some_and(|task| {
                    matches!(task.state.as_str(), "done" | "failed")
                        && (dismissed_question
                            || row
                                .decided_at
                                .zip(task.ended_at)
                                .is_some_and(|(decided, ended)| decided > ended))
                });
            if !after_ending
                && task.is_none_or(|task| {
                    // A returned task's new attempt did not ask what an earlier one was answered.
                    task.ended_at.is_some()
                        || row.target_version < task.result_revision
                        || self.results.get(&task.id).is_some_and(|result| {
                            result.version > 0
                                && row.decided_at.is_some_and(|at| at <= result.created_at)
                        })
                })
            {
                return true;
            }
        }
        row.space_id
            .zip(row.requester_agent_id)
            .is_some_and(|asker| !self.agents.contains(&asker))
    }

    /// A deleted task's decisions stay closed to Not me once nobody waits.
    fn refuses_not_me(&self, row: &request::Model) -> bool {
        row.from_task_deleted && self.gone(row)
    }
}

/// The IDs of `rows` that a Not me closes rather than reopens.
pub(super) async fn closing_voids(
    c: &impl ConnectionTrait,
    rows: &[&request::Model],
) -> Result<HashSet<Uuid>, DbErr> {
    if rows.is_empty() {
        return Ok(HashSet::new());
    }
    let askers = askers(c, rows.iter().copied()).await?;
    Ok(rows
        .iter()
        .filter(|row| askers.gone(row))
        .map(|row| row.id)
        .collect())
}

async fn askers<'a>(
    c: &impl ConnectionTrait,
    rows: impl IntoIterator<Item = &'a request::Model>,
) -> Result<Askers, DbErr> {
    let rows: Vec<_> = rows
        .into_iter()
        .filter(|row| matches!(row.kind.as_str(), "question" | "approval"))
        .collect();
    let task_ids: Vec<_> = rows.iter().filter_map(|row| row.from_task_id).collect();
    let tasks = TaskRepository::builder()
        .connection(c)
        .build()
        .by_ids(&task_ids)
        .await?;
    let spaces: Vec<_> = rows.iter().filter_map(|row| row.space_id).collect();
    let results = TaskResultRepository::builder()
        .connection(c)
        .build()
        .latest_for_tasks(&task_ids)
        .await?;
    let agents = working_agents(c, &spaces).await?;
    Ok(Askers {
        tasks: tasks.into_iter().map(|task| (task.id, task)).collect(),
        results,
        agents,
    })
}

pub(super) async fn working_agents(
    c: &impl ConnectionTrait,
    spaces: &[Uuid],
) -> Result<HashSet<(Uuid, Uuid)>, DbErr> {
    let repo = MemberRepository::builder().connection(c).build();
    let members = repo.agents_in_spaces(spaces).await?;
    let sponsors: BTreeSet<_> = members.iter().map(|row| row.account_id).collect();
    let sponsors: Vec<_> = sponsors.into_iter().collect();
    // A Viewer sponsor caps each of their agents at Viewer.
    let viewers: HashSet<_> = repo
        .active_sponsors_in_spaces(spaces, &sponsors)
        .await?
        .into_iter()
        .filter(|row| row.role == "viewer")
        .map(|row| (row.space_id, row.account_id))
        .collect();
    Ok(members
        .into_iter()
        .filter(|row| row.state == "active" && row.role != "viewer")
        .filter(|row| !viewers.contains(&(row.space_id, row.account_id)))
        .filter_map(|row| Some((row.space_id, row.agent_id?)))
        .collect())
}

struct NotMeReadContext {
    askers: Askers,
    /// Held Not me holds by the decision they void, resolved at `now`.
    holds: HashMap<Uuid, ResolvedPick>,
    now: DateTime<Utc>,
    reader: space_person::Model,
    entries: HashMap<Uuid, entry::Model>,
    proposals: HashMap<Uuid, proposal::Model>,
    versions: HashMap<(Uuid, i64), bool>,
    knowledge_relays: HashMap<(Uuid, i64), relay::Model>,
    mark_relays: HashMap<Uuid, (relay::Model, Uuid)>,
    requests: HashMap<Uuid, request::Model>,
    relays: HashMap<(Uuid, Uuid), relay::Model>,
    decisions: HashSet<(Uuid, Uuid)>,
    erased_proposals: HashSet<Uuid>,
}

/// Reads exact decisions under the reader's current request access, without substituting a later decision.
pub async fn read_not_me_states(
    c: &impl ConnectionTrait,
    tenant_id: Uuid,
    reader: Uuid,
    targets: &[DecisionTarget],
    settings: &LibrarySettings,
) -> Result<HashMap<DecisionTarget, NotMeRead>, PersonRequestError> {
    read_not_me_states_within(c, (tenant_id, reader, None), targets, settings).await
}

/// Reads exact decisions under the reader's current request access, narrowed to `token_space` if given.
pub async fn read_not_me_states_within(
    c: &impl ConnectionTrait,
    (tenant_id, reader, token_space): (Uuid, Uuid, Option<Uuid>),
    targets: &[DecisionTarget],
    settings: &LibrarySettings,
) -> Result<HashMap<DecisionTarget, NotMeRead>, PersonRequestError> {
    let mut out: HashMap<_, _> = targets
        .iter()
        .map(|target| (*target, NotMeRead::NotFound))
        .collect();
    if targets.is_empty() {
        return Ok(out);
    }
    let Some(reader) = not_me_reader(c, tenant_id, reader).await? else {
        return Ok(out);
    };
    out.extend(task_not_me_states(c, tenant_id, &reader, token_space, targets).await?);
    if targets
        .iter()
        .any(|target| !matches!(target, DecisionTarget::Task { .. }))
    {
        let context = not_me_read_context(c, tenant_id, reader, token_space, targets).await?;
        for target in targets
            .iter()
            .filter(|target| !matches!(target, DecisionTarget::Task { .. }))
        {
            out.insert(*target, context.read(*target, settings)?);
        }
    }
    Ok(out)
}

async fn task_not_me_states(
    c: &impl ConnectionTrait,
    tenant: Uuid,
    reader: &space_person::Model,
    token_space: Option<Uuid>,
    targets: &[DecisionTarget],
) -> Result<HashMap<DecisionTarget, NotMeRead>, PersonRequestError> {
    let pairs: BTreeSet<_> = targets
        .iter()
        .filter_map(|target| match *target {
            DecisionTarget::Task {
                task_id,
                decision_id,
            } => Some((task_id, decision_id)),
            _ => None,
        })
        .collect();
    if pairs.is_empty() {
        return Ok(HashMap::new());
    }
    let task_ids: Vec<_> = pairs
        .iter()
        .map(|(id, _)| *id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let decision_ids: Vec<_> = pairs
        .iter()
        .map(|(_, id)| *id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let tasks = readable_verdict_tasks(c, tenant, reader.id, token_space, &task_ids).await?;
    let linked_tasks = verdict_task_ids(c, tenant, &decision_ids).await?;
    let relays = standalone_verdict_relays(c, tenant, &decision_ids).await?;
    Ok(pairs
        .into_iter()
        .filter_map(|(task_id, decision_id)| {
            let task = tasks
                .get(&task_id)
                .filter(|_| linked_tasks.get(&decision_id) == Some(&task_id))?;
            let relay = relays
                .get(&decision_id)
                .filter(|row| row.space_id == task.space_id)?;
            let state = if relay.person_id == reader.id {
                NotMeRead::State(Box::new(task_not_me_state(task, relay, reader)))
            } else {
                NotMeRead::Hidden
            };
            Some((
                DecisionTarget::Task {
                    task_id,
                    decision_id,
                },
                state,
            ))
        })
        .collect())
}

async fn standalone_verdict_relays(
    c: &impl ConnectionTrait,
    tenant: Uuid,
    decision_ids: &[Uuid],
) -> Result<HashMap<Uuid, relay::Model>, DbErr> {
    Ok(RequestRelayRepository::builder()
        .connection(c)
        .build()
        .by_ids(tenant, decision_ids)
        .await?
        .into_iter()
        .filter(|row| row.tenant_id == tenant && row.request_id.is_none())
        .map(|row| (row.id, row))
        .collect())
}

async fn readable_verdict_tasks(
    c: &impl ConnectionTrait,
    tenant: Uuid,
    reader: Uuid,
    token_space: Option<Uuid>,
    task_ids: &[Uuid],
) -> Result<HashMap<Uuid, space_task::Model>, PersonRequestError> {
    let tasks = TaskRepository::builder()
        .connection(c)
        .build()
        .by_ids(task_ids)
        .await?;
    let spaces: Vec<_> = tasks
        .iter()
        .filter(|row| row.tenant_id == tenant)
        .map(|row| row.space_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let allowed = not_me_read_spaces(c, tenant, reader, &spaces).await?;
    Ok(tasks
        .into_iter()
        .filter(|row| row.tenant_id == tenant && allowed.contains(&row.space_id))
        .filter(|row| token_space.is_none_or(|space| row.space_id == space))
        .map(|row| (row.id, row))
        .collect())
}

async fn verdict_task_ids(
    c: &impl ConnectionTrait,
    tenant: Uuid,
    decision_ids: &[Uuid],
) -> Result<HashMap<Uuid, Uuid>, DbErr> {
    let verdicts = TaskVerdictRepository::builder()
        .connection(c)
        .build()
        .by_ids(decision_ids)
        .await?;
    let results: Vec<_> = verdicts
        .iter()
        .filter(|row| row.tenant_id == tenant)
        .map(|row| row.task_result_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let tasks: HashMap<_, _> = TaskResultRepository::builder()
        .connection(c)
        .build()
        .by_ids(&results)
        .await?
        .into_iter()
        .filter(|row| row.tenant_id == tenant)
        .map(|row| (row.id, row.task_id))
        .collect();
    Ok(verdicts
        .into_iter()
        .filter(|row| row.tenant_id == tenant)
        .filter_map(|row| Some((row.id, *tasks.get(&row.task_result_id)?)))
        .collect())
}

fn task_not_me_state(
    task: &space_task::Model,
    relay: &relay::Model,
    reader: &space_person::Model,
) -> NotMe {
    NotMe {
        state: if relay.voided_at.is_some() {
            "voided"
        } else {
            "available"
        }
        .into(),
        operation: "not_me_task".into(),
        request: None,
        decision: Some(relay.id.to_string()),
        mode: Some("preview".into()),
        entry: None,
        task: Some(Box::new(
            NotMeTask::builder()
                .task_id(encode_task_id(task.random_id))
                .key(format_key(KeyKind::Task, task.number))
                .build(),
        )),
        version: None,
        mark: None,
        voided_by: relay.voided_by.map(|id| PersonRequestPerson {
            id: id.to_string(),
            name: reader.name.clone(),
            former: false,
        }),
        hold: None,
    }
}

async fn not_me_read_context(
    c: &impl ConnectionTrait,
    tenant: Uuid,
    reader: space_person::Model,
    token_space: Option<Uuid>,
    targets: &[DecisionTarget],
) -> Result<NotMeReadContext, PersonRequestError> {
    let pairs = request_pairs(targets);
    let mut knowledge_pairs = knowledge_pairs(targets);
    let mark_relays = load_mark_relays(c, tenant, targets).await?;
    let knowledge_relays = RequestRelayRepository::builder()
        .connection(c)
        .build()
        .by_knowledge_pairs(&knowledge_pairs)
        .await?;
    let ids = unique_uuids(
        pairs
            .iter()
            .map(|(id, _)| *id)
            .chain(knowledge_relays.iter().filter_map(|row| row.request_id)),
    );
    let (requests, proposals, decisions, erased_proposals) =
        not_me_requests(c, tenant, reader.id, &ids).await?;
    let relays: HashMap<_, _> = RequestRelayRepository::builder()
        .connection(c)
        .token_space(token_space)
        .build()
        .for_reader(reader.id, &pairs)
        .await?
        .into_iter()
        .filter_map(|relay| Some(((relay.request_id?, relay.id), relay)))
        .collect();
    knowledge_pairs.extend(relay_knowledge_pairs(&relays, &proposals));
    let entry_ids = unique_uuids(
        knowledge_pairs
            .iter()
            .map(|(id, _)| *id)
            .chain(relays.values().filter_map(|row| row.knowledge_id))
            .chain(mark_relays.values().map(|(_, entry_id)| *entry_id)),
    );
    let entries = not_me_entries(c, tenant, reader.id, &entry_ids).await?;
    let versions = existing_versions(c, &knowledge_pairs).await?;
    let knowledge_relays = knowledge_relays
        .into_iter()
        .filter_map(|row| Some(((row.knowledge_id?, row.version?), row)))
        .collect();
    let askers = askers(c, requests.values()).await?;
    let now = super::live_database_now(c).await?;
    let holds = not_me_holds(c, &ids, now).await?;
    Ok(NotMeReadContext {
        askers,
        holds,
        now,
        entries,
        proposals,
        versions,
        knowledge_relays,
        mark_relays,
        reader,
        requests,
        relays,
        decisions,
        erased_proposals,
    })
}

fn relay_knowledge_pairs(
    relays: &HashMap<(Uuid, Uuid), relay::Model>,
    proposals: &HashMap<Uuid, proposal::Model>,
) -> impl Iterator<Item = (Uuid, i64)> {
    relays
        .values()
        .filter_map(move |relay| match relay.operation.as_str() {
            APPROVE_KNOWLEDGE => relay.knowledge_id.zip(relay.version),
            DECLINE_KNOWLEDGE => relay.proposal_id.and_then(|id| {
                let proposal = proposals.get(&id)?;
                Some((proposal.knowledge_id, proposal.base_version?))
            }),
            _ => None,
        })
}

async fn existing_versions(
    c: &impl ConnectionTrait,
    pairs: &[(Uuid, i64)],
) -> Result<HashMap<(Uuid, i64), bool>, PersonRequestError> {
    let mut versions = HashMap::new();
    let repository = crate::repository::KnowledgeVersionRepository::builder()
        .connection(c)
        .build();
    let pairs: BTreeSet<_> = pairs.iter().copied().collect();
    for chunk in pairs.into_iter().collect::<Vec<_>>().chunks(RESULT_BATCH) {
        let rows = repository.by_pairs_with_predecessors(chunk).await?;
        versions.extend(
            rows.iter()
                .filter(|row| chunk.contains(&(row.knowledge_id, row.version)))
                .filter(|row| row.erased_at.is_none())
                .map(|row| {
                    let has_previous = row.version == 1
                        || rows.iter().any(|previous| {
                            previous.knowledge_id == row.knowledge_id
                                && previous.version < row.version
                                && previous.erased_at.is_none()
                        });
                    ((row.knowledge_id, row.version), has_previous)
                }),
        );
    }
    Ok(versions)
}

async fn not_me_holds(
    c: &impl ConnectionTrait,
    requests: &[Uuid],
    now: DateTime<Utc>,
) -> Result<HashMap<Uuid, ResolvedPick>, PersonRequestError> {
    let repository = RequestHoldRepository::builder().connection(c).build();
    let held = repository.active_for_requests(requests).await?;
    Ok(repository
        .resolve(held.into_values().collect(), now)
        .await?
        .into_iter()
        .filter_map(|pick| Some((pick.hold.decision_id?, pick)))
        .collect())
}

type ExactRequestDecisions = (
    HashMap<Uuid, request::Model>,
    HashMap<Uuid, proposal::Model>,
    HashSet<(Uuid, Uuid)>,
    HashSet<Uuid>,
);

async fn not_me_requests(
    c: &impl ConnectionTrait,
    tenant: Uuid,
    reader: Uuid,
    ids: &[Uuid],
) -> Result<ExactRequestDecisions, PersonRequestError> {
    let mut requests = Vec::new();
    let mut proposals = HashMap::new();
    let mut decisions = HashSet::new();
    let mut erased_proposals = HashSet::new();
    for chunk in ids.chunks(RESULT_BATCH) {
        requests.extend(
            PersonRequestRepository::builder()
                .connection(c)
                .build()
                .by_ids(chunk)
                .await?,
        );
        for (child, _) in KnowledgeProposalRepository::builder()
            .connection(c)
            .build()
            .children(chunk)
            .await?
        {
            if let Some(id) = child.decision_id {
                decisions.insert((child.request_id, id));
            }
            if child.erased_at.is_some() {
                erased_proposals.insert(child.id);
            }
            proposals.insert(child.id, child);
        }
    }
    let spaces: Vec<_> = requests
        .iter()
        .filter(|row| row.tenant_id == tenant)
        .filter_map(|row| row.space_id)
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let allowed = not_me_read_spaces(c, tenant, reader, &spaces).await?;
    let requests: HashMap<_, _> = requests
        .into_iter()
        .filter(|row| {
            row.tenant_id == tenant && row.space_id.is_some_and(|id| allowed.contains(&id))
        })
        .map(|row| (row.id, row))
        .collect();
    proposals.retain(|_, child| requests.contains_key(&child.request_id));
    Ok((requests, proposals, decisions, erased_proposals))
}

async fn not_me_read_spaces(
    c: &impl ConnectionTrait,
    tenant: Uuid,
    reader: Uuid,
    spaces: &[Uuid],
) -> Result<HashSet<Uuid>, PersonRequestError> {
    let mut allowed = HashSet::new();
    for chunk in spaces.chunks(RESULT_BATCH) {
        allowed.extend(
            MemberRepository::builder()
                .connection(c)
                .build()
                .active_sponsors_in_spaces(chunk, &[reader])
                .await?
                .into_iter()
                .filter(|member| member.tenant_id == tenant)
                .map(|member| member.space_id),
        );
    }
    Ok(allowed)
}

impl NotMeReadContext {
    fn read_mark(&self, mark_id: Uuid, settings: &LibrarySettings) -> NotMeRead {
        let Some((relay, entry_id)) = self.mark_relays.get(&mark_id) else {
            return NotMeRead::NotFound;
        };
        let Some(entry) = self.entries.get(entry_id) else {
            return NotMeRead::NotFound;
        };
        if relay.person_id != self.reader.id {
            return NotMeRead::Hidden;
        }
        NotMeRead::State(Box::new(not_me_mark_state(
            relay,
            entry,
            (&self.reader, settings),
        )))
    }

    fn resolve_target(
        &self,
        target: DecisionTarget,
    ) -> Result<(&relay::Model, &request::Model), NotMeRead> {
        match target {
            DecisionTarget::Request {
                request_id,
                decision_id,
            } => {
                let request = self.requests.get(&request_id).ok_or(NotMeRead::NotFound)?;
                let Some(relay) = self.relays.get(&(request_id, decision_id)) else {
                    let in_decisions = self.decisions.contains(&(request_id, decision_id));
                    return Err(missing_relay_error(request, decision_id, in_decisions));
                };
                Ok((relay, request))
            }
            DecisionTarget::Knowledge { entry_id, version } => {
                if !self.entries.contains_key(&entry_id)
                    || !self.versions.contains_key(&(entry_id, version))
                {
                    return Err(NotMeRead::NotFound);
                }
                let relay = self
                    .knowledge_relays
                    .get(&(entry_id, version))
                    .ok_or(NotMeRead::Hidden)?;
                let request = relay
                    .request_id
                    .and_then(|id| self.requests.get(&id))
                    .ok_or(NotMeRead::NotFound)?;
                Ok((relay, request))
            }
            DecisionTarget::KnowledgeMark { .. } | DecisionTarget::Task { .. } => {
                Err(NotMeRead::NotFound)
            }
        }
    }

    fn erased_knowledge_target(&self, relay: &relay::Model) -> bool {
        if relay.voided_at.is_some() {
            return false;
        }
        match relay.operation.as_str() {
            APPROVE_KNOWLEDGE => relay
                .knowledge_id
                .zip(relay.version)
                .is_none_or(|pair| self.versions.get(&pair) != Some(&true)),
            DECLINE_KNOWLEDGE => relay.proposal_id.is_none_or(|id| {
                self.proposals.get(&id).is_none_or(|proposal| {
                    proposal.base_version.is_some_and(|version| {
                        !self
                            .versions
                            .contains_key(&(proposal.knowledge_id, version))
                    })
                })
            }),
            _ => false,
        }
    }

    fn read(
        &self,
        target: DecisionTarget,
        settings: &LibrarySettings,
    ) -> Result<NotMeRead, PersonRequestError> {
        if let DecisionTarget::KnowledgeMark { mark_id } = target {
            return Ok(self.read_mark(mark_id, settings));
        }
        if matches!(target, DecisionTarget::Task { .. }) {
            return Ok(NotMeRead::NotFound);
        }
        let (relay, request) = match self.resolve_target(target) {
            Ok(pair) => pair,
            Err(early) => return Ok(early),
        };
        if self.erased_knowledge_target(relay)
            || relay
                .proposal_id
                .is_some_and(|id| self.erased_proposals.contains(&id))
            || relay.person_id != self.reader.id
            || (relay.operation != APPROVE_KNOWLEDGE
                && relay.voided_at.is_none()
                && (!matches!(request.status.as_str(), "pending" | "resolved")
                    || (!self.holds.contains_key(&relay.id)
                        && self.askers.refuses_not_me(request))))
        {
            return Ok(NotMeRead::Hidden);
        }
        let entry = relay.knowledge_id.and_then(|id| self.entries.get(&id));
        let mut state = not_me_state(relay, request, entry, (&self.reader, settings))?;
        if let Some(pick) = self.holds.get(&relay.id) {
            self.read_hold(&mut state, pick);
        }
        Ok(NotMeRead::State(Box::new(state)))
    }

    /// A counting hold reads `held`; one past its deadline has voided the decision.
    fn read_hold(&self, state: &mut NotMe, pick: &ResolvedPick) {
        if pick.effective.expired_at().is_some() {
            state.state = "voided".into();
            state.voided_by = Some(PersonRequestPerson {
                id: self.reader.id.to_string(),
                name: self.reader.name.clone(),
                former: false,
            });
            return;
        }
        state.state = "held".into();
        state.hold = Some(Box::new(RequestHold {
            id: pick.hold.id.to_string(),
            kind: pick.hold.kind.clone(),
            option: None,
            decision: state.decision.clone(),
            deadline: ApiTime(pick.effective.deadline()),
            server_time: ApiTime(self.now),
            state: pick.hold.state.clone(),
            beaten_by: None,
        }));
    }
}

fn not_me_state(
    relay: &relay::Model,
    request: &request::Model,
    entry: Option<&entry::Model>,
    (reader, settings): (&space_person::Model, &LibrarySettings),
) -> Result<NotMe, PersonRequestError> {
    let approval = relay.operation == APPROVE_KNOWLEDGE;
    let mut state = NotMe {
        state: if relay.voided_at.is_some() {
            "voided"
        } else {
            "available"
        }
        .into(),
        operation: if approval {
            "not_me_knowledge"
        } else {
            "not_me_request"
        }
        .into(),
        request: None,
        decision: None,
        mode: None,
        entry: None,
        task: None,
        version: None,
        mark: None,
        voided_by: relay.voided_by.map(|id| PersonRequestPerson {
            id: id.to_string(),
            name: reader.name.clone(),
            former: false,
        }),
        hold: None,
    };
    if approval {
        let entry = entry.ok_or(PersonRequestError::NotFound)?;
        state.entry = Some(Box::new(not_me_entry(entry, settings)));
        state.version = relay.version;
    } else {
        state.request = Some(Box::new(NotMeRequest {
            id: request.id.to_string(),
            key: format_key(
                KeyKind::Request,
                request.number.ok_or(PersonRequestError::NotFound)?,
            ),
            short_link: request_short_link(settings, &request.link_token),
        }));
        state.decision = Some(relay.id.to_string());
        state.mode = Some(not_me_mode(request, &relay.operation).into());
    }
    Ok(state)
}

async fn load_mark_relays(
    c: &impl ConnectionTrait,
    tenant: Uuid,
    targets: &[DecisionTarget],
) -> Result<HashMap<Uuid, (relay::Model, Uuid)>, PersonRequestError> {
    let mark_ids: Vec<Uuid> = targets
        .iter()
        .filter_map(|target| match target {
            DecisionTarget::KnowledgeMark { mark_id } => Some(*mark_id),
            _ => None,
        })
        .collect();
    if mark_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let mark_rows = KnowledgeMarkRepository::builder()
        .connection(c)
        .build()
        .by_ids(tenant, &mark_ids)
        .await?;
    let relays: HashMap<Uuid, relay::Model> = RequestRelayRepository::builder()
        .connection(c)
        .build()
        .by_ids(tenant, &mark_ids)
        .await?
        .into_iter()
        .filter(|row| row.tenant_id == tenant && row.operation == "up_to_date_knowledge")
        .map(|row| (row.id, row))
        .collect();
    Ok(mark_rows
        .into_iter()
        .filter_map(|mark| Some((mark.id, (relays.get(&mark.id)?.clone(), mark.knowledge_id))))
        .collect())
}

fn unique_uuids(ids: impl IntoIterator<Item = Uuid>) -> Vec<Uuid> {
    ids.into_iter()
        .collect::<HashSet<_>>()
        .into_iter()
        .collect()
}

pub(super) fn not_me_mark_entry(
    mark_id: Uuid,
    entry: &entry::Model,
    settings: &LibrarySettings,
) -> NotMe {
    NotMe {
        state: "available".into(),
        operation: "not_me_knowledge".into(),
        request: None,
        decision: None,
        mode: None,
        entry: Some(Box::new(not_me_entry(entry, settings))),
        task: None,
        version: None,
        mark: Some(mark_id.to_string()),
        voided_by: None,
        hold: None,
    }
}

pub(super) fn not_me_mark_state(
    relay: &relay::Model,
    entry: &entry::Model,
    (reader, settings): (&space_person::Model, &LibrarySettings),
) -> NotMe {
    NotMe {
        state: if relay.voided_at.is_some() {
            "voided"
        } else {
            "available"
        }
        .into(),
        operation: "not_me_knowledge".into(),
        request: None,
        decision: None,
        mode: None,
        entry: Some(Box::new(not_me_entry(entry, settings))),
        task: None,
        version: None,
        mark: Some(relay.id.to_string()),
        voided_by: relay.voided_by.map(|id| PersonRequestPerson {
            id: id.to_string(),
            name: reader.name.clone(),
            former: false,
        }),
        hold: None,
    }
}

fn not_me_entry(entry: &entry::Model, settings: &LibrarySettings) -> NotMeEntry {
    NotMeEntry {
        id: entry.id.to_string(),
        key: format_key(KeyKind::Knowledge, entry.number),
        short_link: entry
            .deleted_at
            .is_none()
            .then(|| {
                super::short_links::short_link(
                    settings,
                    super::short_links::LinkKind::Knowledge,
                    &entry.link_token,
                )
            })
            .flatten(),
    }
}

fn not_me_mode(request: &request::Model, operation: &str) -> &'static str {
    if request.kind == "goal_proposal"
        || (request.kind == "goal_change" && operation == "approve_goal")
        || request.take_option_id.is_some()
        || matches!(
            operation,
            "accept_task"
                | "ack_goal"
                | "return_task"
                | "decline_task"
                | "confirm_goal"
                | "accept_goal"
                | "offer_goal"
        )
    {
        "preview"
    } else {
        "hold"
    }
}

async fn not_me_entries(
    c: &impl ConnectionTrait,
    tenant: Uuid,
    reader: Uuid,
    ids: &[Uuid],
) -> Result<HashMap<Uuid, entry::Model>, PersonRequestError> {
    let mut entries = Vec::new();
    for chunk in ids.chunks(RESULT_BATCH) {
        entries.extend(
            KnowledgeRepository::builder()
                .connection(c)
                .build()
                .by_ids(chunk)
                .await?,
        );
    }
    let spaces: Vec<_> = entries
        .iter()
        .filter(|row| row.tenant_id == tenant)
        .map(|row| row.space_id)
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let allowed = not_me_read_spaces(c, tenant, reader, &spaces).await?;
    Ok(entries
        .into_iter()
        .filter(|row| row.tenant_id == tenant && allowed.contains(&row.space_id))
        .map(|row| (row.id, row))
        .collect())
}

#[derive(Clone, Debug, Default, serde::Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub struct NotMeRequestInput {
    #[serde(default)]
    #[builder(default = None)]
    pub decision: Option<String>,
    #[serde(default)]
    #[builder(default = None)]
    pub quote: Option<String>,
    /// From the web: count down before the decision is taken back, ten seconds unless the server sets another time.
    #[serde(default)]
    #[builder(default = None)]
    pub hold: Option<bool>,
    /// From the web: keep the decision by ending the held Not me.
    #[serde(default)]
    #[builder(default = None)]
    pub undo: Option<bool>,
    /// The ID of the caller's held Not me this call was made against; absent for none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub held: Option<String>,
    #[serde(default)]
    #[builder(default = None)]
    pub confirm: Option<bool>,
    #[serde(default)]
    #[builder(default = None)]
    pub preview: Option<Vec<String>>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum NotMeStep {
    Hold,
    Undo,
    Void,
}

pub async fn not_me_request(
    write: &mut crate::Write<'_>,
    caller: &crate::Caller,
    target: super::PersonRequestTarget<'_>,
    input: NotMeRequestInput,
) -> Result<super::DecidedRequest, PersonRequestError> {
    let call = match target {
        PersonRequestTarget::Id(id) => CallTarget::Object(TargetKind::Request, id),
        PersonRequestTarget::Space { space, .. } => CallTarget::Space(space),
    };
    write
        .begin_operation(caller, WriteOperation::NotMeRequest, call)
        .await??;
    let (observed, relay, step) = selected_not_me(write, caller, target, &input).await?;
    lorebay_http::record_write_target(Some(observed.id));
    if observed.kind == "ownership"
        && matches!(relay.operation.as_str(), "offer_goal" | "accept_goal")
    {
        return Box::pin(super::goals::not_me_offer(
            write,
            caller,
            target,
            (&relay, step, input),
        ))
        .await;
    }
    dispatch_not_me(write, caller, target, (&observed, &relay, step, input))
        .boxed()
        .await
}

async fn dispatch_not_me(
    write: &mut crate::Write<'_>,
    caller: &crate::Caller,
    target: super::PersonRequestTarget<'_>,
    (observed, relay, step, input): (&request::Model, &relay::Model, NotMeStep, NotMeRequestInput),
) -> Result<super::DecidedRequest, PersonRequestError> {
    if observed.kind == "goal_proposal"
        && matches!(relay.operation.as_str(), "approve_goal" | "decline_goal")
    {
        return Box::pin(super::goals::not_me_goal_proposal(
            write,
            caller,
            (observed, relay, step, input),
        ))
        .await;
    }
    if observed.kind == "goal_change" && relay.operation == "approve_goal" {
        return Box::pin(super::goals::not_me_goal_change(
            write,
            caller,
            (observed, relay, step, input),
        ))
        .await;
    }
    if observed.kind == "result" {
        return super::verdict_not_me::not_me_verdict(write, caller, target, (relay, step, input))
            .await;
    }
    if relay.operation == "ack_goal" {
        return Box::pin(not_me_ack(write, caller, target, (relay, step, input))).await;
    }
    if relay.operation == "confirm_goal" {
        return Box::pin(not_me_goal(write, caller, target, (relay, step, input))).await;
    }
    if observed.take_option_id.is_some() {
        return not_me_offer(write, caller, target, (relay, step, input)).await;
    }
    if observed.kind != "knowledge" {
        return not_me_decision(
            write,
            caller,
            target,
            (relay, step, input.quote, input.held.as_deref()),
        )
        .await;
    }
    not_me_proposal(
        write,
        caller,
        observed,
        (relay, step, input.quote, input.held.as_deref()),
    )
    .await
}

async fn selected_not_me(
    write: &mut crate::Write<'_>,
    caller: &crate::Caller,
    target: PersonRequestTarget<'_>,
    input: &NotMeRequestInput,
) -> Result<(request::Model, relay::Model, NotMeStep), PersonRequestError> {
    let step = not_me_step(caller, input)?;
    let decision = input
        .decision
        .as_deref()
        .map(parse_decision_id)
        .transpose()?;
    let observed = not_me_parent(write, caller, target).await?;
    if !caller.is_agent() && step != NotMeStep::Undo && decision.is_none() {
        return Err(super::request_ask::invalid(
            "decision",
            message!(messages, "core-validation-failed-decision-id"),
        ));
    }
    let relay = match decision {
        Some(decision) => relay_for_void(write, caller, &observed, decision).await?,
        None if step == NotMeStep::Undo => latest_hold_relay(write, caller, &observed).await?,
        None => latest_relay_for_void(write, caller, &observed).await?,
    };
    Ok((observed, relay, step))
}

fn not_me_step(
    caller: &crate::Caller,
    input: &NotMeRequestInput,
) -> Result<NotMeStep, PersonRequestError> {
    // An unnamed agent is refused before any lookup, so it learns nothing about the target.
    if caller.is_agent() {
        caller.agent()?;
    }
    if input
        .held
        .as_deref()
        .is_some_and(|id| stored_id(id).is_none())
    {
        return Err(super::request_ask::invalid(
            "held",
            message!(messages, "core-validation-failed-held-id"),
        ));
    }
    let (hold, undo) = (input.hold == Some(true), input.undo == Some(true));
    if hold && input.held.is_some() {
        return Err(super::request_ask::invalid(
            "held",
            message!(messages, "core-validation-failed-hold-and-held"),
        ));
    }
    if !hold && !undo {
        return Ok(NotMeStep::Void);
    }
    if caller.channel != Some(crate::ActorChannel::Web) {
        return Err(PersonRequestError::BrowserOnly);
    }
    if hold && undo {
        return Err(super::request_ask::invalid(
            "undo",
            message!(messages, "core-validation-failed-hold-and-undo"),
        ));
    }
    if input.quote.is_some() {
        return Err(super::request_ask::invalid(
            "quote",
            message!(messages, "core-validation-failed-held-quote"),
        ));
    }
    Ok(if hold {
        NotMeStep::Hold
    } else {
        NotMeStep::Undo
    })
}

/// Takes back a relayed decline of a Knowledge proposal.
async fn not_me_proposal(
    write: &mut crate::Write<'_>,
    caller: &crate::Caller,
    observed: &request::Model,
    (recorded, step, quote, held): (&relay::Model, NotMeStep, Option<String>, Option<&str>),
) -> Result<super::DecidedRequest, PersonRequestError> {
    let mut locked = lock_not_me_target(write, caller, observed, recorded).await?;
    let hold =
        settle_for_not_me(write, caller, &mut locked.parent, (recorded.id, step, held)).await?;
    if step == NotMeStep::Undo {
        return judge_undo(write, caller, &locked.parent, (hold, recorded)).await;
    }
    let relay = locked_relay(write, caller, locked.parent.id, recorded).await?;
    if relay.operation == APPROVE_KNOWLEDGE {
        relay_gate(
            write,
            caller,
            RelayTarget::Entry(&locked.parent, &locked.entry),
            (quote.is_some(), RelayAct::TakeBack),
        )
        .await?;
        return Err(super::request_ask::invalid(
            "decision",
            message!(messages, "core-validation-failed-not-me-knowledge"),
        ));
    }
    if locked.proposal.erased_at.is_some()
        || locked.proposal.status != "rejected"
        || locked.proposal.decision_id != Some(relay.id)
        || !matches!(locked.parent.status.as_str(), "pending" | "resolved")
        || base_version_erased(write.transaction(), &locked.proposal).await?
    {
        return Err(PersonRequestError::NotFound);
    }
    check_reopened_waiter(write, caller, &locked).await?;
    if step == NotMeStep::Hold {
        return hold_not_me(write, caller, &locked.parent, relay.id).await;
    }
    let act = (quote, RelayAct::TakeBack);
    let target = RelayTarget::Entry(&locked.parent, &locked.entry);
    let context = relay_context(write, caller, target, act).await?;
    let removed = context.map_or_else(Vec::new, |context| context.removed);
    finish_not_me(write, caller, locked, relay, removed).await
}

async fn base_version_erased(
    tx: &sea_orm::DatabaseTransaction,
    proposal: &proposal::Model,
) -> Result<bool, DbErr> {
    let Some(version) = proposal.base_version else {
        return Ok(false);
    };
    Ok(KnowledgeVersionRepository::builder()
        .connection(tx)
        .build()
        .find_by_number(&proposal.knowledge_id.to_string(), version)
        .await?
        .is_none_or(|row| row.erased_at.is_some()))
}

/// Settles a due hold, and takes back the one still counting on this decision for an Undo or a
/// plain Not me when the caller's `held` precondition matches.
async fn settle_for_not_me(
    write: &mut crate::Write<'_>,
    caller: &crate::Caller,
    row: &mut request::Model,
    (decision, step, held): (Uuid, NotMeStep, Option<&str>),
) -> Result<Option<space_request_hold::Model>, PersonRequestError> {
    let sent = held.and_then(stored_id);
    if !caller.is_agent() && step == NotMeStep::Undo && sent.is_none() {
        return Err(super::request_ask::invalid(
            "held",
            message!(messages, "core-validation-failed-held-id"),
        ));
    }
    let person = stored_id(caller.person_id());
    let repo = RequestHoldRepository::builder()
        .connection(write.transaction())
        .build();
    let Some(hold) = repo.active(row.id).await? else {
        return check_missing_not_me_hold(write, row, (step, sent, person)).await;
    };
    let own = !caller.is_agent() && hold.kind == "not_me" && Some(hold.holder_person_id) == person;
    let action = not_me_hold_action(&hold, (decision, step, sent, own));
    let now = stored_time(write.now_millis()?)?.with_timezone(&Utc);
    let settled = settle_or_take_back_hold(write, row, now, action, hold).await?;
    check_settled_not_me_hold(write, caller, row, (&settled, step, sent, own)).await?;
    Ok(Some(settled))
}

fn not_me_hold_action(
    hold: &space_request_hold::Model,
    (decision, step, sent, own): (Uuid, NotMeStep, Option<Uuid>, bool),
) -> HoldAction {
    if step == NotMeStep::Hold || hold.decision_id != Some(decision) {
        return HoldAction::Keep;
    }
    match sent {
        Some(id) if own && hold.id == id => HoldAction::TakeBack,
        Some(_) => HoldAction::Keep,
        None if own && step == NotMeStep::Void => HoldAction::Keep,
        None => HoldAction::TakeBack,
    }
}

async fn check_missing_not_me_hold(
    write: &crate::Write<'_>,
    row: &request::Model,
    (step, sent, person): (NotMeStep, Option<Uuid>, Option<Uuid>),
) -> Result<Option<space_request_hold::Model>, PersonRequestError> {
    let Some(id) = sent else {
        return Ok(None);
    };
    if step == NotMeStep::Undo && has_settled_not_me_hold(write, row.id, id, person).await? {
        return Ok(None);
    }
    Err(held_changed_none(row))
}

async fn check_settled_not_me_hold(
    write: &crate::Write<'_>,
    caller: &crate::Caller,
    row: &request::Model,
    (settled, step, sent, own): (&space_request_hold::Model, NotMeStep, Option<Uuid>, bool),
) -> Result<(), PersonRequestError> {
    if caller.is_agent() {
        return Ok(());
    }
    match step {
        NotMeStep::Hold if own && settled.state == "held" => Err(held_changed_not_me(row)),
        NotMeStep::Void if own && settled.state == "held" => Err(held_changed_not_me(row)),
        NotMeStep::Void
            if sent
                .is_some_and(|id| !(own && settled.id == id && settled.state == "taken_back")) =>
        {
            Err(if own && settled.state == "held" {
                held_changed_not_me(row)
            } else {
                held_changed_none(row)
            })
        }
        NotMeStep::Undo
            if sent
                .is_some_and(|id| !(own && settled.id == id && settled.state == "taken_back")) =>
        {
            let id = sent.unwrap_or_default();
            if settled.state != "held"
                && has_settled_not_me_hold(write, row.id, id, stored_id(caller.person_id())).await?
            {
                return Ok(());
            }
            Err(if own && settled.state == "held" {
                held_changed_not_me(row)
            } else {
                held_changed_none(row)
            })
        }
        _ => Ok(()),
    }
}

async fn has_settled_not_me_hold(
    write: &crate::Write<'_>,
    request_id: Uuid,
    hold_id: Uuid,
    person: Option<Uuid>,
) -> Result<bool, PersonRequestError> {
    Ok(RequestHoldRepository::builder()
        .connection(write.transaction())
        .build()
        .for_requests(&[request_id])
        .await?
        .into_iter()
        .any(|hold| {
            hold.id == hold_id
                && hold.kind == "not_me"
                && hold.state == "settled"
                && Some(hold.holder_person_id) == person
        }))
}

fn held_changed_not_me(row: &request::Model) -> PersonRequestError {
    PersonRequestError::HeldChanged(message!(
        messages,
        "request-held-changed-not-me",
        request = named_request(row, "the")
    ))
}

fn held_changed_none(row: &request::Model) -> PersonRequestError {
    PersonRequestError::HeldChanged(message!(
        messages,
        "request-held-changed-none",
        request = named_request(row, "the")
    ))
}

async fn hold_not_me(
    write: &mut crate::Write<'_>,
    caller: &crate::Caller,
    row: &request::Model,
    decision: Uuid,
) -> Result<super::DecidedRequest, PersonRequestError> {
    let active = RequestHoldRepository::builder()
        .connection(write.transaction())
        .build()
        .active(row.id)
        .await?;
    if active.is_some() {
        return Err(super::request_ask::invalid(
            "hold",
            message!(
                messages,
                "core-validation-failed-held-decision",
                request = named_request(row, "the")
            ),
        ));
    }
    insert_hold(write, caller, row, HoldKind::NotMe { decision }).await?;
    let holder = require_stored_id(caller.person_id())?;
    record_hold(write, row, (holder, decision), crate::REQUEST_HELD).await?;
    super::goals::refresh_request_goals(write, from_ref(row)).await?;
    not_me_result(write, caller, row, Vec::new()).await
}

/// Records a held Not me's own events, which reach its holder's account alone.
pub(super) async fn record_hold(
    write: &mut crate::Write<'_>,
    row: &request::Model,
    (holder, decision): (Uuid, Uuid),
    kind: crate::EventKind,
) -> Result<(), PersonRequestError> {
    let account = write
        .state()
        .person_identities_in(write.transaction(), row.tenant_id, &[holder])
        .await?
        .get(&holder)
        .map(|(account, _)| *account);
    let metadata = BTreeMap::from([
        ("decision".into(), serde_json::json!(decision)),
        (crate::HOLDER_ACCOUNT_ID.into(), serde_json::json!(account)),
    ]);
    let refs = vec![object_refs("request", row.id, row.space_id)];
    write.record_holder_event(kind, (&row.tenant_id.to_string(), holder), (refs, metadata));
    Ok(())
}

/// An Undo is judged on the hold alone: a settled one has already voided its relay.
async fn judge_undo(
    write: &mut crate::Write<'_>,
    caller: &crate::Caller,
    row: &request::Model,
    (hold, relay): (Option<space_request_hold::Model>, &relay::Model),
) -> Result<super::DecidedRequest, PersonRequestError> {
    let person = stored_id(caller.person_id());
    let own = |hold: &space_request_hold::Model, state: &str| {
        hold.state == state
            && hold.decision_id == Some(relay.id)
            && Some(hold.holder_person_id) == person
    };
    if hold.is_some_and(|hold| own(&hold, "taken_back")) {
        return not_me_result(write, caller, row, Vec::new()).await;
    }
    let settled = RequestHoldRepository::builder()
        .connection(write.transaction())
        .build()
        .for_requests(&[row.id])
        .await?
        .into_iter()
        .find(|hold| own(hold, "settled"));
    Err(match settled {
        Some(hold) => taken_back_receipt(write, caller, row, (relay, &hold)).await?,
        None => super::request_ask::invalid(
            "undo",
            message!(messages, "core-validation-failed-no-not-me"),
        ),
    })
}

async fn taken_back_receipt(
    write: &crate::Write<'_>,
    caller: &crate::Caller,
    row: &request::Model,
    (relay, hold): (&relay::Model, &space_request_hold::Model),
) -> Result<PersonRequestError, PersonRequestError> {
    let person = PersonRepository::builder()
        .connection(write.transaction())
        .build()
        .by_ids(&caller.tenant_id, &[caller.person_id().to_owned()])
        .await?
        .pop()
        .ok_or(PersonRequestError::NotFound)?;
    Ok(PersonRequestError::AlreadyDecided(message!(
        messages,
        "request-already-decided-taken-back",
        person = Value::Text(person.name),
        request = named_request(row, "the"),
        noun = Value::Message(decision_noun(
            (&row.kind, row.reverses_decision),
            Some(&relay.operation)
        )),
        time = Value::Time {
            at: hold.deadline_at.to_utc(),
            zone: None,
            style: TimeStyle::Time,
        }
    )))
}

async fn finish_not_me(
    write: &mut crate::Write<'_>,
    caller: &crate::Caller,
    locked: super::person_request_apply::LockedProposalChild,
    relay: relay::Model,
    removed: Vec<String>,
) -> Result<super::DecidedRequest, PersonRequestError> {
    let before = locked.parent.clone();
    let now = write.now_millis()?;
    let child = (locked.parent, locked.proposal, locked.entry);
    let parent = reopen_decline(write, child, relay.person_id, now).await?;
    record_void(write, caller, (&before, &parent), (relay, now)).await?;
    not_me_result(write, caller, &parent, removed).await
}

/// Takes back a relayed Question answer or plain Approval decision.
async fn not_me_decision(
    write: &mut crate::Write<'_>,
    caller: &crate::Caller,
    target: super::PersonRequestTarget<'_>,
    (recorded, step, quote, held): (&relay::Model, NotMeStep, Option<String>, Option<&str>),
) -> Result<super::DecidedRequest, PersonRequestError> {
    let (mut row, _) =
        lock_decision_target(write, caller, target, WriteOperation::NotMeRequest).await?;
    let hold = settle_for_not_me(write, caller, &mut row, (recorded.id, step, held)).await?;
    if step == NotMeStep::Undo {
        super::goals::refresh_request_goals(write, from_ref(&row)).await?;
        return judge_undo(write, caller, &row, (hold, recorded)).await;
    }
    let relay = locked_relay(write, caller, row.id, recorded).await?;
    let asker = askers(write.transaction(), [&row]).await?;
    if row.status != "resolved" || row.decision_id != Some(relay.id) || asker.refuses_not_me(&row) {
        return Err(PersonRequestError::NotFound);
    }
    if step == NotMeStep::Hold {
        return hold_not_me(write, caller, &row, relay.id).await;
    }
    let act = (quote, RelayAct::TakeBack);
    let context = relay_context(write, caller, RelayTarget::Request(&row), act).await?;
    let removed = context.map_or_else(Vec::new, |context| context.removed);
    let at = write.now_millis()?;
    let before = row.clone();
    let parent = if row.kind == "goal_change" {
        Box::pin(super::goals::reopen_goal_change(
            write,
            row,
            relay.person_id,
        ))
        .await?
    } else if matches!(
        row.kind.as_str(),
        "achievement" | "blocked_goal" | "ownership"
    ) {
        super::goals::reopen_goal_request(write, row, relay.person_id)
            .boxed()
            .await?
    } else {
        reopen_request(write, row, relay.person_id, at).await?
    };
    record_void(write, caller, (&before, &parent), (relay, at)).await?;
    super::goals::record_reopened_stale(write, &parent, require_stored_id(caller.person_id())?)?;
    queue_offer_void_withdrawal(write, &parent, at)?;
    // After the record, which gives the task's waiting entry its actor.
    reconcile_request_at(write, &parent, at, DueVoids::Settle).await?;
    super::goals::refresh_request_goals(write, from_ref(&parent)).await?;
    not_me_result(write, caller, &parent, removed).await
}

/// Withdraws an answered task offer after the recipient confirms what taking it back does.
async fn not_me_offer(
    write: &mut crate::Write<'_>,
    caller: &crate::Caller,
    target: super::PersonRequestTarget<'_>,
    (recorded, step, input): (&relay::Model, NotMeStep, NotMeRequestInput),
) -> Result<super::DecidedRequest, PersonRequestError> {
    let prep = prepare_preview_not_me(
        write,
        caller,
        target,
        (recorded, step, input.quote.as_deref(), "offer"),
    )
    .await?;
    if prep.row.status != "resolved" || prep.row.decision_id != Some(prep.relay.id) {
        return Err(PersonRequestError::NotFound);
    }
    let preview = offer_preview_lines(write, &prep.row).await?;
    let removed = finish_preview_not_me(
        write,
        caller,
        (&prep.row, &prep.relay, prep.sign_in),
        input,
        preview,
    )
    .await?;
    let at = write.now_millis()?;
    let before = prep.row.clone();
    let parent = reopen_request(write, prep.row, prep.relay.person_id, at).await?;
    record_void(write, caller, (&before, &parent), (prep.relay, at)).await?;
    queue_offer_void_withdrawal(write, &parent, at)?;
    reconcile_request_at(write, &parent, at, DueVoids::Settle).await?;
    super::goals::refresh_request_goals(write, from_ref(&parent)).await?;
    not_me_result(write, caller, &parent, removed).await
}

async fn offer_preview_lines(
    write: &crate::Write<'_>,
    row: &request::Model,
) -> Result<Vec<Message>, PersonRequestError> {
    let request = Value::Text(format_key(
        KeyKind::Request,
        row.number.ok_or(PersonRequestError::NotFound)?,
    ));
    let mut lines = vec![message!(
        messages,
        "request-take-back-withdraws-offer",
        request = request
    )];
    let Some(task_id) = row.from_task_id.filter(|_| !row.from_task_deleted) else {
        return Ok(lines);
    };
    let Some(task) = TaskRepository::builder()
        .connection(write.transaction())
        .build()
        .by_id(&task_id.to_string())
        .await?
    else {
        return Ok(lines);
    };
    let task_key = Value::Text(format_key(KeyKind::Task, task.number));
    if taker(row).is_some() && task.state == "planned" {
        let current = PersonRequestRepository::builder()
            .connection(write.transaction())
            .build()
            .latest_offer_for_task(task.tenant_id, task.id)
            .await?
            .filter(|latest| latest.created_at >= task.state_changed_at);
        if current.is_some_and(|latest| latest.id == row.id) {
            lines.push(message!(
                messages,
                "request-take-back-releases-offer",
                task = task_key
            ));
        }
    } else if row.resolution_option_id == row.take_option_id
        && row.waits_on == Some(task.person_id)
        && matches!(task.state.as_str(), "working" | "waiting")
    {
        let state = Value::Message(message!(
            messages,
            "request-task-state",
            state = Value::Text(task.state.clone())
        ));
        lines.push(message!(
            messages,
            "request-take-back-keeps-claim",
            task = task_key,
            state = state
        ));
    }
    Ok(lines)
}

pub(super) struct PreviewedNotMe {
    pub sign_in: Option<RelaySignIn>,
    pub row: request::Model,
    pub relay: relay::Model,
}

pub(super) async fn prepare_preview_not_me(
    write: &mut crate::Write<'_>,
    caller: &crate::Caller,
    target: super::PersonRequestTarget<'_>,
    (recorded, step, quote, kind): (&relay::Model, NotMeStep, Option<&str>, &str),
) -> Result<PreviewedNotMe, PersonRequestError> {
    let (row, _) =
        lock_decision_target(write, caller, target, WriteOperation::NotMeRequest).await?;
    let relay = locked_relay(write, caller, row.id, recorded).await?;
    check_preview_not_me(write, caller, (row, relay), (step, quote, kind)).await
}

pub(super) async fn check_preview_not_me(
    write: &mut crate::Write<'_>,
    caller: &crate::Caller,
    (row, relay): (request::Model, relay::Model),
    (step, quote, kind): (NotMeStep, Option<&str>, &str),
) -> Result<PreviewedNotMe, PersonRequestError> {
    if step != NotMeStep::Void {
        let field = if step == NotMeStep::Hold {
            "hold"
        } else {
            "undo"
        };
        return Err(super::request_ask::invalid(
            field,
            message!(
                messages,
                "core-validation-failed-preview-only",
                kind = Value::Text(kind.to_owned())
            ),
        ));
    }
    let sign_in = relay_gate(
        write,
        caller,
        RelayTarget::Request(&row),
        (quote.is_some(), RelayAct::TakeBack),
    )
    .await?;
    Ok(PreviewedNotMe {
        sign_in,
        row,
        relay,
    })
}

pub(super) fn preview_matches(
    offered: &[lorebay_messages::Locale],
    lines: &[Message],
    sent: &[String],
) -> bool {
    // A reader sends back the lines in the language they read them in.
    offered.iter().any(|locale| {
        let rendered: Option<Vec<_>> = lines.iter().map(|line| line.render(locale)).collect();
        rendered.as_deref() == Some(sent)
    })
}

pub(super) async fn finish_preview_not_me(
    write: &crate::Write<'_>,
    caller: &crate::Caller,
    (request, relay, sign_in): (&request::Model, &relay::Model, Option<RelaySignIn>),
    input: NotMeRequestInput,
    mut preview: Vec<Message>,
) -> Result<Vec<String>, PersonRequestError> {
    let id_line = message!(
        messages,
        "request-take-back-decision-id",
        id = Value::Text(relay.id.to_string())
    );
    let with_id = if input.decision.is_none() {
        preview.push(id_line);
        None
    } else {
        let mut alternate = preview.clone();
        alternate.push(id_line);
        Some(alternate)
    };
    let noun = decision_noun(
        (&request.kind, request.reverses_decision),
        Some(&relay.operation),
    );
    confirm_void_preview(
        write,
        (input.confirm, input.preview),
        noun,
        preview,
        with_id,
    )?;
    let words = relay_words(
        write,
        caller,
        RelayTarget::Request(request),
        (sign_in, input.quote, RelayAct::TakeBack),
    )
    .await?;
    Ok(words.map_or_else(Vec::new, |words| words.removed))
}

pub(super) fn confirm_void_preview(
    write: &crate::Write<'_>,
    (confirm, sent): (Option<bool>, Option<Vec<String>>),
    noun: Message,
    preview: Vec<Message>,
    alternate: Option<Vec<Message>>,
) -> Result<(), PersonRequestError> {
    let Some(sent) = sent.filter(|_| confirm == Some(true)) else {
        return Err(PersonRequestError::ConfirmRequired { noun, preview });
    };
    let offered = write.handle().catalogs().offered();
    if !preview_matches(offered, &preview, &sent)
        && !alternate
            .as_deref()
            .is_some_and(|alt| preview_matches(offered, alt, &sent))
    {
        return Err(PersonRequestError::PreviewChanged { noun, preview });
    }
    Ok(())
}

pub(super) fn parse_decision_id(value: &str) -> Result<Uuid, PersonRequestError> {
    Uuid::parse_str(value).map_err(|_| {
        super::request_ask::invalid(
            "decision",
            message!(messages, "core-validation-failed-decision-id"),
        )
    })
}

/// Voids a relay and records it, once its request waits again.
pub(super) async fn record_void(
    write: &mut crate::Write<'_>,
    caller: &crate::Caller,
    (before, parent): (&request::Model, &request::Model),
    (relay, at): (relay::Model, i64),
) -> Result<(), PersonRequestError> {
    let relayed = (relay.id, relay.agent_id);
    let actor = require_stored_id(caller.person_id())?;
    void_relay(write, relay, actor, at).await?;
    record_request_void(write, caller, (before, parent), relayed, (actor, at))
}

pub(super) async fn void_relay(
    write: &crate::Write<'_>,
    relay: relay::Model,
    actor: Uuid,
    at: i64,
) -> Result<(), PersonRequestError> {
    RequestRelayRepository::builder()
        .connection(write.transaction())
        .build()
        .void(relay, actor, at)
        .await?;
    Ok(())
}

pub(super) fn record_request_void(
    write: &mut crate::Write<'_>,
    caller: &crate::Caller,
    (before, parent): (&request::Model, &request::Model),
    (decision, relay_agent): (Uuid, Uuid),
    (actor, at): (Uuid, i64),
) -> Result<(), PersonRequestError> {
    write.record_kind_metadata(
        WriteOperation::NotMeRequest,
        crate::REQUEST_DECISION_VOIDED,
        &caller.tenant_id,
        void_fact(before, parent, decision),
    );
    queue_taken_back(
        write,
        parent,
        (decision, relay_agent),
        actor,
        stored_time(at)?,
    );
    Ok(())
}

fn void_fact(
    before: &request::Model,
    parent: &request::Model,
    decision: Uuid,
) -> (Vec<crate::Refs>, BTreeMap<String, serde_json::Value>) {
    let mut metadata = super::person_request_events::request_event_metadata(
        before,
        crate::REQUEST_DECISION_VOIDED,
        false,
    );
    metadata.insert("after".into(), serde_json::json!(parent.status));
    metadata.insert(
        crate::REQUEST_WAITS_ON_AFTER.into(),
        serde_json::json!(
            (parent.status == "pending")
                .then_some(parent.waits_on)
                .flatten()
        ),
    );
    metadata.insert("decision".into(), serde_json::json!(decision));
    let refs = vec![object_refs("request", parent.id, parent.space_id)];
    (refs, metadata)
}

/// Applies a held Not me at its deadline, under the request lock. A declined create also needs its
/// entry, which the caller locks before the request; one that joined late is locked here.
pub(super) async fn settle_void(
    write: &mut crate::Write<'_>,
    row: &mut request::Model,
    hold: &space_request_hold::Model,
    deadline: DateTime<Utc>,
) -> Result<(), PersonRequestError> {
    let relay = RequestRelayRepository::builder()
        .connection(write.transaction())
        .build()
        .locked(
            row.id,
            hold.decision_id
                .ok_or_else(|| anyhow::anyhow!("Held Not me names no decision"))?,
        )
        .await?
        .ok_or_else(|| anyhow::anyhow!("Held Not me has no relay"))?;
    let (decision, relay_agent, holder, at) = (
        relay.id,
        relay.agent_id,
        hold.holder_person_id,
        deadline.timestamp_millis(),
    );
    let before = row.clone();
    let knowledge = relay.operation == "decline_knowledge";
    // Reopening clears the decision time used to detect a gap between blockers.
    let wait_started_at = Box::pin(reopened_wait_start(write, row)).await?;
    let parent = reopen_held_request(write, (&before, &relay), (holder, at)).await?;
    RequestRelayRepository::builder()
        .connection(write.transaction())
        .build()
        .void(relay, holder, at)
        .await?;
    write.record_settled_hold(
        (WriteOperation::NotMeRequest, &hold.tenant_id.to_string()),
        holder,
        deadline,
        void_fact(&before, &parent, decision),
    );
    super::goals::record_reopened_stale(write, &parent, holder)?;
    queue_taken_back(
        write,
        &parent,
        (decision, relay_agent),
        holder,
        deadline.fixed_offset(),
    );
    queue_offer_void_withdrawal(write, &parent, at)?;
    // A Knowledge batch blocks no task.
    if !knowledge {
        reconcile_request_at(write, &parent, at, DueVoids::Leave { wait_started_at }).await?;
    }
    *row = parent;
    Ok(())
}

async fn reopen_held_request(
    write: &mut crate::Write<'_>,
    (before, relay): (&request::Model, &relay::Model),
    (holder, at): (Uuid, i64),
) -> Result<request::Model, PersonRequestError> {
    if relay.operation == "decline_knowledge" {
        let (proposal, entry) = declined_child(write, relay).await?;
        reopen_decline(
            write,
            (before.clone(), proposal, entry),
            relay.person_id,
            at,
        )
        .await
    } else if before.kind == "goal_change" {
        Box::pin(super::goals::reopen_goal_change(
            write,
            before.clone(),
            holder,
        ))
        .await
    } else if matches!(
        before.kind.as_str(),
        "achievement" | "blocked_goal" | "ownership"
    ) {
        super::goals::reopen_goal_request(write, before.clone(), relay.person_id)
            .boxed()
            .await
    } else {
        reopen_request(write, before.clone(), relay.person_id, at).await
    }
}

async fn declined_child(
    write: &crate::Write<'_>,
    relay: &relay::Model,
) -> Result<(proposal::Model, entry::Model), PersonRequestError> {
    let id = relay.proposal_id.ok_or(PersonRequestError::NotFound)?;
    let proposal = KnowledgeProposalRepository::builder()
        .connection(write.transaction())
        .build()
        .by_id(&id.to_string())
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    let entries = KnowledgeRepository::builder()
        .connection(write.transaction())
        .build();
    let entry = if proposal.action == "create" {
        // FOR NO KEY UPDATE, as a submission already holds it: restoring changes no key.
        let id = BTreeSet::from([proposal.knowledge_id]);
        let space = proposal.space_id.to_string();
        entries.lock_targets(&space, &[], &id).await?.pop()
    } else {
        entries.by_ids(&[proposal.knowledge_id]).await?.pop()
    }
    .ok_or(PersonRequestError::NotFound)?;
    Ok((proposal, entry))
}

pub(super) async fn not_me_result(
    write: &crate::Write<'_>,
    caller: &crate::Caller,
    parent: &request::Model,
    removed: Vec<String>,
) -> Result<super::DecidedRequest, PersonRequestError> {
    let request = super::person_requests::person_request_result(
        &caller.tenant_id,
        Some(caller),
        (write.handle(), write.state()),
        parent.space_id.map(|id| id.to_string()).as_deref(),
        super::key::ItemRef::Id(&parent.id.to_string()),
    )
    .await?;
    Ok(super::DecidedRequest {
        request,
        removed,
        erasure_entry_id: None,
        yielded: None,
    })
}

pub(super) async fn locked_relay(
    write: &crate::Write<'_>,
    caller: &crate::Caller,
    request: Uuid,
    observed: &relay::Model,
) -> Result<relay::Model, PersonRequestError> {
    let relay = RequestRelayRepository::builder()
        .token_space(caller.token_space())
        .connection(write.transaction())
        .build()
        .locked(request, observed.id)
        .await?
        .filter(|row| {
            row.person_id == observed.person_id
                && Some(row.person_id) == stored_id(caller.person_id())
        })
        .ok_or(PersonRequestError::NotFound)?;
    if relay.voided_at.is_some() {
        return Err(PersonRequestError::AlreadyDecided(message!(
            messages,
            "request-already-decided"
        )));
    }
    Ok(relay)
}

/// What a decision is called where Not me names it.
pub(super) fn decision_noun(
    (kind, reverses): (&str, Option<Uuid>),
    operation: Option<&str>,
) -> Message {
    let operation = match operation {
        Some("decline_request") if kind == "question" => "dismiss_question",
        Some("decline_goal") if reverses.is_some() => "dismiss_goal",
        other => other.unwrap_or_default(),
    };
    message!(
        messages,
        "request-decision-noun",
        operation = Value::Text(operation.to_owned())
    )
}

async fn latest_hold_relay(
    write: &crate::Write<'_>,
    caller: &crate::Caller,
    observed: &request::Model,
) -> Result<relay::Model, PersonRequestError> {
    let person = stored_id(caller.person_id()).ok_or(PersonRequestError::NotFound)?;
    let decision = RequestHoldRepository::builder()
        .connection(write.transaction())
        .build()
        .for_requests(&[observed.id])
        .await?
        .into_iter()
        .find(|hold| hold.kind == "not_me" && hold.holder_person_id == person)
        .and_then(|hold| hold.decision_id)
        .ok_or(PersonRequestError::NotFound)?;
    RequestRelayRepository::builder()
        .token_space(caller.token_space())
        .connection(write.transaction())
        .build()
        .peek(observed.id, decision)
        .await?
        .filter(|row| row.person_id == person)
        .ok_or(PersonRequestError::NotFound)
}

async fn latest_relay_for_void(
    write: &crate::Write<'_>,
    caller: &crate::Caller,
    observed: &request::Model,
) -> Result<relay::Model, PersonRequestError> {
    let person = stored_id(caller.person_id()).ok_or(PersonRequestError::NotFound)?;
    let fallback = (observed.kind == "knowledge").then_some(APPROVE_KNOWLEDGE);
    if let Some(relay) = RequestRelayRepository::builder()
        .token_space(caller.token_space())
        .connection(write.transaction())
        .build()
        .latest_for_person((observed.tenant_id, observed.id), person, fallback)
        .await?
    {
        return Ok(relay);
    }
    Err(own_decision_refusal(write, observed, Some(person), None)
        .await?
        .unwrap_or(PersonRequestError::NotFound))
}

async fn relay_for_void(
    write: &crate::Write<'_>,
    caller: &crate::Caller,
    observed: &request::Model,
    decision: Uuid,
) -> Result<relay::Model, PersonRequestError> {
    let relay = RequestRelayRepository::builder()
        .token_space(caller.token_space())
        .connection(write.transaction())
        .build()
        .peek(observed.id, decision)
        .await?;
    let person = stored_id(caller.person_id());
    let Some(relay) = relay.filter(|relay| Some(relay.person_id) == person) else {
        return Err(
            own_decision_refusal(write, observed, person, Some(decision))
                .await?
                .unwrap_or(PersonRequestError::NotFound),
        );
    };
    Ok(relay)
}

async fn own_decision_refusal(
    write: &crate::Write<'_>,
    observed: &request::Model,
    person: Option<Uuid>,
    decision: Option<Uuid>,
) -> Result<Option<PersonRequestError>, PersonRequestError> {
    let decided_it = match decision {
        Some(decision) => observed.decision_id == Some(decision),
        None => observed.decision_id.is_some(),
    } && observed.decided_by == person
        && observed.decided_channel.as_deref() != Some("relay");
    let own = decided_it
        || KnowledgeProposalRepository::builder()
            .connection(write.transaction())
            .build()
            .children(&[observed.id])
            .await?
            .iter()
            .any(|(child, _)| {
                let matches_id = match decision {
                    Some(decision) => child.decision_id == Some(decision),
                    None => child.decision_id.is_some() && child.status == "rejected",
                };
                matches_id && child.decided_by == person
            });
    Ok(own.then(|| {
        own_decision(decision_noun(
            (&observed.kind, observed.reverses_decision),
            observed.resolution_decision.as_deref(),
        ))
    }))
}

pub(super) fn own_decision(noun: Message) -> PersonRequestError {
    super::request_ask::invalid(
        "decision",
        message!(
            messages,
            "core-validation-failed-own-decision",
            noun = Value::Message(noun)
        ),
    )
}

async fn not_me_parent(
    write: &crate::Write<'_>,
    caller: &crate::Caller,
    target: super::PersonRequestTarget<'_>,
) -> Result<request::Model, PersonRequestError> {
    let repository = PersonRequestRepository::builder()
        .token_space(caller.token_space())
        .connection(write.transaction())
        .build();
    let (space, item) = match target {
        super::PersonRequestTarget::Id(id) => (
            repository
                .space_of(&caller.tenant_id, id)
                .await?
                .ok_or(PersonRequestError::NotFound)?
                .to_string(),
            super::key::ItemRef::Id(id),
        ),
        super::PersonRequestTarget::Space { space, request } => (
            space.to_owned(),
            super::key::ItemRef::parse(KeyKind::Request, request),
        ),
    };
    let space = match target {
        super::PersonRequestTarget::Id(_) => not_me_space(write, caller, &space)
            .await
            .map_err(unknown_request)?,
        super::PersonRequestTarget::Space { .. } => not_me_space(write, caller, &space).await?,
    };
    repository
        .read(&space.space.id.to_string(), item)
        .await?
        .ok_or(PersonRequestError::NotFound)
}

async fn lock_not_me_target(
    write: &mut crate::Write<'_>,
    caller: &crate::Caller,
    parent: &request::Model,
    relay: &relay::Model,
) -> Result<super::person_request_apply::LockedProposalChild, PersonRequestError> {
    let (locked, _) = super::person_request_apply::lock_proposal_rows(
        write,
        caller,
        &relay.space_id.to_string(),
        super::key::ItemRef::Id(&parent.id.to_string()),
        (
            &relay
                .proposal_id
                .ok_or(PersonRequestError::NotFound)?
                .to_string(),
            crate::WriteOperation::NotMeRequest,
            None,
            false,
        ),
    )
    .await?;
    Ok(locked)
}

pub(super) async fn check_reopened_waiter(
    write: &crate::Write<'_>,
    caller: &crate::Caller,
    locked: &super::person_request_apply::LockedProposalChild,
) -> Result<(), PersonRequestError> {
    let role = crate::read_role(
        write.transaction(),
        caller.person_id(),
        &locked.proposal.space_id.to_string(),
    )
    .await?;
    match role {
        Some(super::SpaceRole::Admin | super::SpaceRole::Owner) => return Ok(()),
        Some(super::SpaceRole::Contributor)
            if locked.parent.reverses_decision.is_some()
                || Some(locked.parent.requested_by) != stored_id(caller.person_id()) => {}
        _ => return Err(super::SpaceAccessError::PermissionRequired.into()),
    }
    let children = KnowledgeProposalRepository::builder()
        .connection(write.transaction())
        .build()
        .children(&[locked.parent.id])
        .await?;
    if children.iter().any(|(child, entry)| {
        (child.id == locked.proposal.id || child.status == "pending")
            && entry
                .as_ref()
                .is_some_and(|entry| super::knowledge_rules::is_rule_change(entry, child))
    }) {
        return Err(super::SpaceAccessError::PermissionRequired.into());
    }
    Ok(())
}

async fn reopen_decline(
    write: &crate::Write<'_>,
    (parent, proposal, entry): (request::Model, proposal::Model, entry::Model),
    person: Uuid,
    now: i64,
) -> Result<request::Model, PersonRequestError> {
    let created = proposal.action == "create" && entry.latest_version.is_none();
    KnowledgeProposalRepository::builder()
        .connection(write.transaction())
        .build()
        .update(reopened_proposal(proposal))
        .await?;
    if created {
        restore_create(write, entry, now).await?;
    }
    reopen_parent(write, parent, person).await
}

pub(super) fn reopened_proposal(model: proposal::Model) -> proposal::ActiveModel {
    use sea_orm::Set;
    let mut proposal = model.into_active_model();
    proposal.status = Set("pending".into());
    proposal.decision_id = Set(None);
    proposal.decided_by = Set(None);
    proposal.decided_at = Set(None);
    proposal.decided_channel = Set(None);
    proposal.decided_device = Set(None);
    proposal.decided_tool = Set(None);
    proposal.decline_reason = Set(None);
    proposal.decline_duplicate_of = Set(None);
    proposal.reject_reason = Set(None);
    proposal.edited = Set(false);
    proposal.held_edit = Set(None);
    proposal.held_edit_by = Set(None);
    proposal
}

pub(super) async fn reopen_parent(
    write: &crate::Write<'_>,
    parent: request::Model,
    person: Uuid,
) -> Result<request::Model, PersonRequestError> {
    let requests = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build();
    let original = parent;
    let mut reopened = original.clone();
    apply_due_void(&mut reopened, person);
    if original.status == "resolved"
        && let Some(task) = original.from_task_id
        && requests.open_task(task).await?.is_none()
    {
        reopened.open_task_id = Some(task);
    }
    Ok(requests
        .update(reopened.into_active_model().reset_all())
        .await?)
}

/// Puts a Question or plain Approval back to its decider, or closes it with `not_me`: an offer, or
/// one nobody waits on.
/// No `open_task_id`: only a Knowledge batch takes the task's later proposals.
async fn reopen_request(
    write: &crate::Write<'_>,
    mut row: request::Model,
    person: Uuid,
    at: i64,
) -> Result<request::Model, PersonRequestError> {
    let closing = closing_voids(write.transaction(), &[&row]).await?;
    apply_due_void(&mut row, person);
    if closing.contains(&row.id) {
        close_void(&mut row, person);
    }
    if row.status == "withdrawn" {
        let id = person.to_string();
        let name = people_names(
            write.transaction(),
            &row.tenant_id.to_string(),
            from_ref(&id),
        )
        .await?
        .remove(&id)
        .ok_or_else(|| anyhow::anyhow!("Not me holder name is missing"))?;
        apply_offer_void_meta(&mut row, stored_time(at)?.to_utc(), Some(&name));
    }
    super::goals::stale_reopened_gate(write, &mut row).await?;
    if row.kind == "question" && row.blocking {
        let finished = row.from_task_deleted
            || match row.from_task_id {
                Some(task_id) => TaskRepository::builder()
                    .connection(write.transaction())
                    .build()
                    .by_id(&task_id.to_string())
                    .await?
                    .is_some_and(|task| task.state == "done"),
                None => false,
            };
        if finished {
            row.blocking = false;
        }
    }
    Ok(PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .update(row.into_active_model().reset_all())
        .await?)
}

fn queue_offer_void_withdrawal(
    write: &mut crate::Write<'_>,
    parent: &request::Model,
    at: i64,
) -> Result<(), PersonRequestError> {
    if parent.status == "withdrawn" {
        queue_withdrawal(write, parent, stored_time(at)?);
    }
    Ok(())
}

/// The row as a Not me by `holder` leaves it: a decided one waits on them again, an offer closes
/// withdrawn with `not_me`, and an open batch that waits on no one comes to them.
pub(super) fn apply_due_void(row: &mut request::Model, holder: Uuid) {
    if row.status != "resolved" {
        row.waits_on = row.waits_on.or(Some(holder));
        return;
    }
    if row.take_option_id.is_some() {
        close_void(row, holder);
    } else {
        row.status = "pending".into();
        row.waits_on = Some(holder);
        row.decided_by = None;
        row.decided_at = None;
    }
    row.decided_channel = None;
    row.decided_device = None;
    row.decided_tool = None;
    row.decision_id = None;
    row.resolution_decision = None;
    row.resolution_option_id = None;
    row.resolution_text = None;
    row.picked_up_at = None;
    if row.kind == "achievement"
        && let Some(values) = row
            .values
            .as_mut()
            .and_then(serde_json::Value::as_object_mut)
    {
        values.remove("not_yet_check_id");
    }
}

/// Closes a row that a Not me by `holder` voided.
pub(super) fn close_void(row: &mut request::Model, holder: Uuid) {
    row.status = "withdrawn".into();
    row.cause = Some("not_me".into());
    row.decided_by = Some(holder);
}

pub(super) fn apply_offer_void_meta(
    row: &mut request::Model,
    at: DateTime<Utc>,
    holder_name: Option<&str>,
) {
    if row.status == "withdrawn" && row.cause.as_deref() == Some("not_me") {
        row.decided_at = Some(at.fixed_offset());
        if let Some(name) = holder_name {
            let reason = crate::StoredReason::coded(
                "request_withdrawn.not_me",
                message!(
                    messages,
                    "request-withdrawn-not-me",
                    name = Value::Text(name.into())
                ),
            );
            crate::StoredReason::set_request(&reason, row);
        }
    }
}

async fn restore_create(
    write: &crate::Write<'_>,
    entry: entry::Model,
    now: i64,
) -> Result<(), PersonRequestError> {
    use sea_orm::Set;
    let space = entry.space_id.to_string();
    SpaceRepository::builder()
        .connection(write.transaction())
        .build()
        .lock_by_id(&space)
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    let repository = KnowledgeRepository::builder()
        .connection(write.transaction())
        .build();
    let path_key = entry.path.to_lowercase();
    let free = repository
        .path_conflicts(&space, &path_key)
        .await?
        .iter()
        .all(|other| other.id == entry.id);
    let mut model = entry.into_active_model();
    model.deleted_at = Set(None);
    model.path_key = Set(free.then_some(path_key));
    model.updated_at = Set(stored_time(now)?);
    repository.update(model).await?;
    Ok(())
}

fn missing_relay_error(
    request: &request::Model,
    decision_id: Uuid,
    in_decisions: bool,
) -> NotMeRead {
    if request.decision_id == Some(decision_id) || in_decisions {
        NotMeRead::Hidden
    } else {
        NotMeRead::NotFound
    }
}

pub(super) async fn not_me_space(
    write: &crate::Write<'_>,
    caller: &crate::Caller,
    space: &str,
) -> Result<super::space_access::AuthorizedSpace, PersonRequestError> {
    use super::space_access::{WRITE_ROLES, check_space_membership, tenant_space};
    let (space_row, _) = tenant_space(write.transaction(), caller, space).await?;
    let id = space_row.id.to_string();
    MemberRepository::builder()
        .connection(write.transaction())
        .build()
        .share_space(&id)
        .await?;
    let space = check_space_membership(write.access(), caller, &id, WRITE_ROLES, false).await?;
    crate::open_space(write, space.space.id, crate::SpaceEntry::Target(space.role)).await?;
    Ok(space)
}

async fn not_me_reader(
    c: &impl ConnectionTrait,
    tenant: Uuid,
    reader: Uuid,
) -> Result<Option<space_person::Model>, PersonRequestError> {
    if TenantRepository::builder()
        .connection(c)
        .build()
        .by_id(&tenant.to_string())
        .await?
        .is_none()
    {
        return Ok(None);
    }
    let Some(reader) = PersonRepository::builder()
        .connection(c)
        .build()
        .by_ids(&tenant.to_string(), &[reader.to_string()])
        .await?
        .into_iter()
        .find(|person| person.removed_at.is_none() && !person.left)
    else {
        return Ok(None);
    };
    Ok(Some(reader))
}

fn request_pairs(targets: &[DecisionTarget]) -> Vec<(Uuid, Uuid)> {
    targets
        .iter()
        .filter_map(|target| match *target {
            DecisionTarget::Request {
                request_id,
                decision_id,
            } => Some((request_id, decision_id)),
            DecisionTarget::Knowledge { .. }
            | DecisionTarget::KnowledgeMark { .. }
            | DecisionTarget::Task { .. } => None,
        })
        .collect::<HashSet<_>>()
        .into_iter()
        .collect()
}

fn knowledge_pairs(targets: &[DecisionTarget]) -> Vec<(Uuid, i64)> {
    targets
        .iter()
        .filter_map(|target| match target {
            DecisionTarget::Knowledge { entry_id, version } => Some((*entry_id, *version)),
            DecisionTarget::Request { .. }
            | DecisionTarget::KnowledgeMark { .. }
            | DecisionTarget::Task { .. } => None,
        })
        .collect::<HashSet<_>>()
        .into_iter()
        .collect()
}
