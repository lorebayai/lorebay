use super::*;
use lorebay_http::ApiTime;
use lorebay_messages::message;
use lorebay_types::{CursorBinding, Reference, SortKey, is_id_shaped, sha256_hex};
use serde::Serialize;
use serde_json::{Map, Value};
use typed_builder::TypedBuilder;
use utoipa::ToSchema;

use super::super::super::{
    agent_waiting::waiting_words_input,
    agent_waiting_list::{audience_refusal, validate_audience_filters},
    decision_channel::DecisionChannel,
    inbox_requests::inbox_now,
    pagination::{cursor_binding, decode_keyset, encode_keyset},
    person_request_list::build_request_relay,
    request_ask::invalid,
    request_decide::{decision_outcome, relay_outcome},
    request_reads::waiting_notice,
    short_links::{request_short_link, short_link},
    space_access::check_active_person,
    waiting_requests::{WaitingRequestFilters, resolve_request_space, validate_request_filters},
};
use crate::entity::space_goal_pursuit;
use crate::repository::{
    GoalPursuitRepository, MemberRepository, RESULT_BATCH, RequestRelayRepository,
};
use crate::{
    LibraryState, LinkKind, NotMeRequest, OperationHandle, PageOptions, PersonRequestError,
    PersonRequestPerson, PersonRequestStatus, RelayOption, RequestAsker, RequestAudience,
    RequestRead, RequestRelay, check_length, encode_task_id, messages,
};

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RelayedDecisionsPage {
    pub server_time: ApiTime,
    pub total: u64,
    pub items: Vec<RequestRead<RelayedDecisionItem>>,
    #[schema(required = true)]
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RelayedDecisionItem {
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    pub operation: String,
    pub request_kind: Option<String>,
    pub space: InboxSpace,
    pub request: Option<NotMeRequest>,
    pub asker: Option<RequestAsker>,
    pub target: Option<RelayedDecisionTarget>,
    pub outcome: String,
    pub channel: String,
    pub channel_code: &'static str,
    pub channel_values: Map<String, Value>,
    pub relay: RequestRelay,
    pub decided_at: ApiTime,
    pub not_me: Option<NotMe>,
    pub not_me_command: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RelayedDecisionTarget {
    pub kind: &'static str,
    pub id: String,
    pub key: String,
    pub title: String,
    #[schema(required = true)]
    pub short_link: Option<String>,
    pub version: Option<i64>,
}

/// Lists only decisions recorded for the signed-in person, including for their own agents.
pub async fn list_relayed_decisions(
    state: &LibraryState,
    caller: &Caller,
    options: PageOptions,
    mut filters: WaitingRequestFilters,
) -> Result<RelayedDecisionsPage, PersonRequestError> {
    options.validate(state.settings().core.pages.largest)?;
    if caller.is_agent() {
        caller.agent()?;
    }
    validate_request_filters(filters.space.as_deref(), filters.kind.as_deref(), None)?;
    if let Some(Reference::Name(name)) = filters.agent.as_deref().map(Reference::parse)
        && (name.trim().is_empty()
            || name.contains('\0')
            || check_length(name, state.settings().core.texts.name).is_err())
    {
        return Err(PersonRequestError::InvalidFilter);
    }
    state
        .run_read(caller, "list_requests", CallTarget::None, async |handle| {
            check_active_person(handle, caller).await?;
            let tx = handle.transaction();
            let audience = state
                .request_audience(tx, caller)
                .await
                .map_err(audience_refusal)?;
            validate_audience_filters(audience, &filters)?;
            let space = resolve_request_space((handle, state), caller, &mut filters.space).await?;
            let owner = (
                require_stored_id(&caller.tenant_id)?,
                require_stored_id(caller.person_id())?,
            );
            let places = relay_spaces(tx, caller, owner, space.as_ref().map(from_ref)).await?;
            let places = list_spaces(tx, (state, caller), places).await?;
            let agent = agent_filter(tx, owner.1, &places, filters.agent.as_deref()).await?;
            let shared = audience == RequestAudience::SharedChannel;
            let scope = serde_json::to_string(&(owner, space, &agent, &filters.kind, shared))
                .map_err(anyhow::Error::from)?;
            let binding = cursor_binding(format!("relayed:{}", sha256_hex(&scope)), 1, caller);
            let cursor = decode_keyset(
                &binding,
                options.cursor.as_deref(),
                PersonRequestError::InvalidCursor,
            )?;
            let marker = match cursor.map(|position| (position.sort_key, position.id)) {
                None => None,
                Some((SortKey::Text(key), id)) if id.is_nil() => Some(key),
                _ => return Err(PersonRequestError::InvalidCursor),
            };
            if space.is_some_and(|id| !places.contains_key(&id)) {
                return Err(PersonRequestError::NotFound);
            }
            read_page(
                (handle, state, caller),
                &places,
                (owner, space, agent),
                (&options, filters.kind.as_deref(), audience),
                (&binding, marker),
            )
            .await
        })
        .await
}

async fn list_spaces(
    tx: &DatabaseTransaction,
    (state, caller): (&LibraryState, &Caller),
    mut places: HashMap<Uuid, InboxSpace>,
) -> Result<HashMap<Uuid, InboxSpace>> {
    let ids: Vec<_> = places.keys().map(|id| (*id, id.to_string())).collect();
    let calls: Vec<_> = ids
        .iter()
        .map(|(_, id)| CallContext {
            caller,
            operation: CallOperation::Read("list_requests"),
            target: CallTarget::Space(id),
            space: None,
            person_add: None,
            new_agent: false,
            host_kind: None,
        })
        .collect();
    let allowances = state.allow_caller_policy_batch(tx, &calls).await?;
    for ((id, _), allowed) in ids.into_iter().zip(allowances) {
        if allowed != Allowance::Allowed {
            places.remove(&id);
        }
    }
    Ok(places)
}

async fn agent_filter(
    tx: &DatabaseTransaction,
    person: Uuid,
    places: &HashMap<Uuid, InboxSpace>,
    agent: Option<&str>,
) -> Result<Option<Vec<Uuid>>, PersonRequestError> {
    let Some(agent) = agent else { return Ok(None) };
    let name = match Reference::parse(agent) {
        Reference::Id(id) => return Ok(Some(vec![id])),
        Reference::Name(name) if is_id_shaped(name) => return Ok(Some(vec![])),
        Reference::Name(name) => name.to_lowercase(),
    };
    let members = MemberRepository::builder()
        .connection(tx)
        .build()
        .agents_in_spaces(&places.keys().copied().collect::<Vec<_>>())
        .await?;
    let ids: Vec<_> = members
        .into_iter()
        .filter(|row| {
            row.account_id == person
                && row
                    .agent_name
                    .as_ref()
                    .is_some_and(|value| value.to_lowercase() == name)
        })
        .filter_map(|row| row.agent_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let erased = erased_people_ids(tx, &ids).await?;
    let ids: Vec<_> = ids.into_iter().filter(|id| !erased.contains(id)).collect();
    if ids.len() > 1 {
        return Err(invalid(
            "agent",
            message!(messages, "request-relayed-ambiguous-agent"),
        ));
    }
    Ok(Some(ids))
}

async fn read_page(
    (handle, state, caller): (OperationHandle<'_>, &LibraryState, &Caller),
    places: &HashMap<Uuid, InboxSpace>,
    (owner, space, agents): ((Uuid, Uuid), Option<Uuid>, Option<Vec<Uuid>>),
    (options, kind, audience): (&PageOptions, Option<&str>, RequestAudience),
    (binding, mut marker): (&CursorBinding, Option<String>),
) -> Result<RelayedDecisionsPage, PersonRequestError> {
    let tx = handle.transaction();
    let access = (caller, state.caller_policy());
    let reader = (state.settings(), caller);
    let repo = RequestRelayRepository::builder().connection(tx).build();
    let (mut items, mut total, mut more) = (Vec::new(), 0, false);
    let (mut scan, mut last_visible) = (None, None);
    let mut more_candidates = !places.is_empty() && !agents.as_ref().is_some_and(Vec::is_empty);
    while more_candidates {
        let mut rows = repo
            .person_page(owner, (space, agents.as_deref()), scan)
            .await?;
        more_candidates = rows.len() == RESULT_BATCH;
        let Some(last) = rows.last() else { break };
        scan = Some((last.created_at, last.id));
        if audience == RequestAudience::SharedChannel {
            rows.retain(|row| row.request_id.is_some());
        }
        let targets = read_relay_targets(tx, access, owner, places, &mut rows).await?;
        rows.retain(|row| {
            kind.is_none_or(|kind| {
                row.request_id
                    .and_then(|id| targets.requests.get(&id))
                    .is_some_and(|request| request_wire_kind(request) == kind)
            })
        });
        total += rows.len() as u64;
        if let Some(key) = &marker {
            let Some(index) = rows
                .iter()
                .position(|row| sha256_hex(&row.id.to_string()) == *key)
            else {
                continue;
            };
            rows.drain(..=index);
            marker = None;
        }
        let remaining = options.page_size as usize - items.len();
        more |= rows.len() > remaining;
        rows.truncate(remaining);
        last_visible = rows.last().map(|row| row.id).or(last_visible);
        let page =
            project_relay_rows(tx, reader, (owner, places), (targets, &rows), audience).await?;
        items.extend(page);
    }
    if marker.is_some() {
        return Err(PersonRequestError::InvalidCursor);
    }
    // The same cursor format protects decision identity and timing in shared channels.
    let next_cursor = last_visible.filter(|_| more).map(|id| {
        let key = SortKey::Text(sha256_hex(&id.to_string()));
        encode_keyset(binding, key, Uuid::nil())
    });
    Ok(RelayedDecisionsPage {
        server_time: ApiTime(inbox_now(handle).await?),
        total,
        items,
        next_cursor,
    })
}

async fn project_relay_rows(
    tx: &DatabaseTransaction,
    (settings, caller): (&LibrarySettings, &Caller),
    (owner, places): ((Uuid, Uuid), &HashMap<Uuid, InboxSpace>),
    (mut targets, rows): (RelayTargets, &[relay::Model]),
    audience: RequestAudience,
) -> Result<Vec<RequestRead<RelayedDecisionItem>>, PersonRequestError> {
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    if audience == RequestAudience::SharedChannel {
        let words = waiting_words_input(settings, tx, caller, "").await?;
        return rows
            .iter()
            .map(|row| {
                let request =
                    &targets.requests[&row.request_id.ok_or(PersonRequestError::NotFound)?];
                Ok(waiting_notice(
                    (&request.id.to_string(), Some(&places[&row.space_id].slug)),
                    &words,
                    PersonRequestStatus::try_from(request.status.as_str())?,
                ))
            })
            .collect();
    }
    targets
        .requests
        .retain(|id, _| rows.iter().any(|row| row.request_id == Some(*id)));
    targets.load_names(tx, owner.0, rows).await?;
    let names = relay_agent_names(tx, &caller.tenant_id, rows, &targets.requests).await?;
    let mut states = relay_not_me(tx, owner, rows, settings, Some(&targets.results)).await?;
    let goals = unique_ids(
        &targets
            .requests
            .values()
            .filter_map(|request| request.goal_id)
            .collect::<Vec<_>>(),
    );
    let pursuits = GoalPursuitRepository::builder()
        .connection(tx)
        .build()
        .for_goals(&goals)
        .await?;
    Ok(rows
        .iter()
        .map(|row| {
            let mut not_me = states.remove(&row.id);
            if let Some(state) = not_me
                .as_mut()
                .filter(|state| caller.is_agent() && state.state == "held")
            {
                state.state = "available".into();
                state.hold = None;
            }
            relayed_item(
                (row, &places[&row.space_id]),
                (&targets, &names),
                (&pursuits, settings),
                not_me,
                !caller.is_agent(),
            )
            .into()
        })
        .collect())
}

fn relayed_item(
    (row, space): (&relay::Model, &InboxSpace),
    (targets, names): (&RelayTargets, &HashMap<(Uuid, Uuid), String>),
    (pursuits, settings): (&[space_goal_pursuit::Model], &LibrarySettings),
    not_me: Option<NotMe>,
    person_read: bool,
) -> RelayedDecisionItem {
    let request = row.request_id.and_then(|id| targets.requests.get(&id));
    let agent = names
        .get(&(row.space_id, row.agent_id))
        .cloned()
        .unwrap_or_default();
    let channel = DecisionChannel::relayed(row, &agent);
    let target = targets.target(row, settings, person_read);
    let mapped = request.and_then(|request| {
        let id = row.mapped_option_id?.to_string();
        option_label(request, &id).map(|label| RelayOption { id, label })
    });
    let attribution = attribution(
        row,
        request,
        targets.results.get(&row.id),
        (target.as_ref(), pursuits),
        &agent,
    );
    let outcome = relay_decision_outcome(row, request, mapped.as_ref());
    let relay = build_request_relay(
        row,
        agent,
        targets.person(row.person_id),
        mapped,
        attribution,
    );
    let not_me_command = not_me
        .as_ref()
        .filter(|_| person_read)
        .and_then(|state| not_me_command(&targets.names.namespace, space, state));
    RelayedDecisionItem {
        id: row.id,
        operation: row.operation.clone(),
        request_kind: request.map(|row| request_wire_kind(row).into()),
        space: space.clone(),
        request: request.map(|row| NotMeRequest {
            id: row.id.to_string(),
            key: row
                .number
                .map(|number| format_key(KeyKind::Request, number))
                .unwrap_or_default(),
            short_link: request_short_link(settings, &row.link_token),
        }),
        asker: request.and_then(|row| targets.asker(row, names)),
        target,
        outcome,
        channel: channel.message().english(),
        channel_code: channel.code(),
        channel_values: channel.values(),
        relay,
        decided_at: ApiTime(row.created_at.to_utc()),
        not_me,
        not_me_command,
    }
}

fn attribution(
    row: &relay::Model,
    request: Option<&request::Model>,
    result: Option<&result::Model>,
    (target, pursuits): (Option<&RelayedDecisionTarget>, &[space_goal_pursuit::Model]),
    agent: &str,
) -> Option<String> {
    if agent.is_empty() || row.channel == "form" {
        return None;
    }
    if let Some(result) = result {
        return (result.agent_id == row.agent_id)
            .then(|| Some(format!("relayed by {agent}, which made {}", target?.key)))
            .flatten();
    }
    let request = request?;
    let raised = request.requester_agent_id == Some(row.agent_id);
    if raised && matches!(request.kind.as_str(), "goal_proposal" | "goal_change") {
        return Some(format!("relayed by {agent}, which proposed it"));
    }
    if let Some(target) = target.filter(|target| target.kind == "goal")
        && matches!(
            request.kind.as_str(),
            "achievement" | "blocked_goal" | "goal_change" | "ownership"
        )
        && pursuits.iter().any(|pursuit| {
            Some(pursuit.goal_id) == request.goal_id
                && pursuit.agent_id == row.agent_id
                && pursuit.started_at <= row.created_at
                && pursuit.ended_at.is_none_or(|end| end >= row.created_at)
        })
    {
        return Some(format!("relayed by {agent}, working on {}", target.key));
    }
    raised
        .then(|| {
            Some(format!(
                "relayed by {agent}, which raised {}",
                format_key(KeyKind::Request, request.number?)
            ))
        })
        .flatten()
}

impl RelayTargets {
    fn person(&self, id: Uuid) -> PersonRequestPerson {
        PersonRequestPerson {
            id: id.to_string(),
            name: self.names.people.get(&id).cloned().unwrap_or_default(),
            former: false,
        }
    }

    fn asker(
        &self,
        row: &request::Model,
        names: &HashMap<(Uuid, Uuid), String>,
    ) -> Option<RequestAsker> {
        let person = self.person(row.requested_by);
        if let Some(agent) = row.requester_agent_id {
            let name = names.get(&(row.space_id?, agent))?.clone();
            return Some(RequestAsker::Agent {
                id: agent.to_string(),
                name,
                sponsor: person,
                vendor: None,
            });
        }
        Some(RequestAsker::Person {
            id: person.id,
            name: person.name,
            former: person.former,
        })
    }

    fn target(
        &self,
        row: &relay::Model,
        settings: &LibrarySettings,
        person_read: bool,
    ) -> Option<RelayedDecisionTarget> {
        let request = row.request_id.and_then(|id| self.requests.get(&id));
        let (key, title) = relay_target(row, self, request);
        let result = self.results.get(&row.id);
        let (kind, link_kind, id, token, version) = if let Some((entry, version)) = self.entry(row)
        {
            (
                "entry",
                LinkKind::Knowledge,
                entry.id.to_string(),
                (entry.deleted_at.is_none() && (person_read || entry.latest_version.is_some()))
                    .then_some(&entry.link_token),
                version,
            )
        } else if let Some(goal) = request
            .filter(|_| result.is_none())
            .and_then(|row| self.goals.get(&row.goal_id?))
        {
            let version = request.map(|row| row.target_version);
            (
                "goal",
                LinkKind::Goal,
                goal.id.to_string(),
                Some(&goal.link_token),
                version,
            )
        } else {
            let task_id = result
                .map(|row| row.task_id)
                .or_else(|| request?.from_task_id)?;
            let task = self.tasks.get(&task_id)?;
            let version = result.map(|row| row.version);
            let id = encode_task_id(task.random_id);
            ("task", LinkKind::Task, id, Some(&task.link_token), version)
        };
        Some(RelayedDecisionTarget {
            kind,
            id,
            key: key?,
            title: title?,
            short_link: token.and_then(|token| short_link(settings, link_kind, token)),
            version,
        })
    }
}

fn relay_decision_outcome(
    row: &relay::Model,
    request: Option<&request::Model>,
    mapped: Option<&RelayOption>,
) -> String {
    if matches!(row.operation.as_str(), "answer_request" | "answer_goal") {
        return request
            .filter(|request| request.decision_id == Some(row.id))
            .map(decision_outcome)
            .or_else(|| mapped.map(|option| option.label.clone()))
            .unwrap_or_else(|| "Answered".into());
    }
    if let Some(request) = request {
        return relay_outcome(request, row);
    }
    match row.operation.as_str() {
        "up_to_date_knowledge" => "Marked up to date",
        "accept_task" => "Accepted",
        "return_task" => "Returned",
        _ => "Declined",
    }
    .into()
}

fn not_me_command(namespace: &str, space: &InboxSpace, state: &NotMe) -> Option<String> {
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
        "lorebay {kind} not-me {id} --{flag} {selector} --space {namespace}/{}",
        space.id
    ))
}
