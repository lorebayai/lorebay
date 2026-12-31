use std::collections::BTreeSet;
use std::iter::once;
use std::slice::from_ref;

use chrono::{DateTime, Utc};
use sea_orm::DatabaseTransaction;
use serde::Serialize;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::repository::{
    AgentArrivalRepository, MemberRepository, PersonRepository, SpaceReach, WaitingAccess,
    WaitingRequestRepository, WaitingSelection,
};
use crate::{
    CallContext, CallTarget, Caller, CallerError, LibrarySettings, LibraryState, OperationHandle,
    PersonRequestStatus, ServerWordPlace, ServerWordsInput,
};

use super::goals::{GateScope, reopened_gates};
use super::person_request_list::{RequestProjectionMode, project_requests_at};
use super::request_ask::{inbox_destination, inbox_with_request};
use super::space_access::check_active_person;
use super::stored::require_stored_id;
use super::{
    PersonRequestError, PersonRequestListItem, SpaceAccessError, WaitingRequestOrder,
    WaitingRequestView, space_address, tenants_by_id,
};

pub(super) const SESSION_START_OPERATION: &str = "get_session_start";

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentWaiting {
    pub text: String,
    pub items: Vec<WaitingRequest>,
    pub more: u64,
    pub elsewhere: u64,
    #[serde(skip)]
    #[builder(default = 0)]
    pub arrival_floor_seq: i64,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct WaitingRequest {
    pub request_id: String,
    pub address: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request: Option<PersonRequestListItem>,
}

/// Reads what waits on the agent's sponsor, with details only from policy-allowed spaces.
pub async fn read_agent_waiting(
    state: &LibraryState,
    caller: &Caller,
    generic: bool,
) -> Result<AgentWaiting, PersonRequestError> {
    state
        .run_read(
            caller,
            SESSION_START_OPERATION,
            CallTarget::None,
            async |handle| {
                let now = super::live_database_now(handle.transaction()).await?;
                read_agent_waiting_unlocked(state, handle, caller, generic, now).await
            },
        )
        .await
}

pub(super) async fn read_agent_waiting_in(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    generic: bool,
    now: DateTime<Utc>,
) -> Result<AgentWaiting, PersonRequestError> {
    let call = CallContext {
        caller,
        operation: SESSION_START_OPERATION.into(),
        target: CallTarget::None,
        space: None,
        person_add: None,
        new_agent: false,
        host_kind: None,
    };
    state
        .allow_call(handle.transaction(), &call)
        .await?
        .map_err(PersonRequestError::from)?;
    read_agent_waiting_unlocked(state, handle, caller, generic, now).await
}

async fn read_agent_waiting_unlocked(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    generic: bool,
    now: DateTime<Utc>,
) -> Result<AgentWaiting, PersonRequestError> {
    check_active_person(handle, caller).await?;
    let agent = caller.agent.as_ref().ok_or(CallerError::AgentNotNamed)?;
    let eligible = WaitingRequestRepository::sponsor_spaces_for(
        handle.transaction(),
        caller.tenant_id.as_str(),
        caller.person_id(),
        None,
    )
    .await?;
    let allowed = readable_waiting_spaces(
        state,
        handle.transaction(),
        caller,
        SESSION_START_OPERATION,
        &eligible,
    )
    .await?;
    let (requests, readable, elsewhere) =
        waiting_requests((handle, state), caller, &allowed, now).await?;
    let arrival_floor_seq = AgentArrivalRepository::builder()
        .connection(handle.transaction())
        .build()
        .max_seq(require_stored_id(&caller.tenant_id)?)
        .await?;
    format_agent_waiting(
        (state, handle.transaction(), caller),
        (&agent.name, generic),
        (requests, readable, elsewhere, arrival_floor_seq),
    )
    .await
}

async fn format_agent_waiting(
    (state, transaction, caller): (&LibraryState, &DatabaseTransaction, &Caller),
    (agent_name, generic): (&str, bool),
    (requests, readable, elsewhere, arrival_floor_seq): (Vec<PersonRequestListItem>, u64, u64, i64),
) -> Result<AgentWaiting, PersonRequestError> {
    if readable == 0 && elsewhere == 0 {
        return Ok(AgentWaiting {
            text: String::new(),
            items: Vec::new(),
            more: 0,
            elsewhere: 0,
            arrival_floor_seq,
        });
    }
    let settings = state.settings();
    let input = waiting_words_input(settings, transaction, caller, agent_name).await?;
    let tail = settings
        .server_words
        .render(ServerWordPlace::InboxTail, &input);
    let concealed =
        super::request_reads::conceals_request_details(state, transaction, caller).await?;
    let candidates = requests
        .into_iter()
        .map(|request| worded_request(request, &input, (generic, concealed)));
    let mut waiting = fill_waiting(candidates, readable, elsewhere, agent_name, tail)?;
    waiting.arrival_floor_seq = arrival_floor_seq;
    Ok(waiting)
}

const WAITING_TEXT_LIMIT: usize = 2000;

pub(super) async fn readable_waiting_spaces(
    state: &LibraryState,
    transaction: &DatabaseTransaction,
    caller: &Caller,
    operation: &'static str,
    eligible: &[Uuid],
) -> Result<Vec<Uuid>, PersonRequestError> {
    let active: BTreeSet<_> = MemberRepository::builder()
        .connection(transaction)
        .build()
        .agent_memberships(require_stored_id(caller.agent()?)?, eligible)
        .await?
        .into_iter()
        .filter(|membership| {
            membership.state == "active" && membership.account_id.to_string() == caller.person_id()
        })
        .map(|membership| membership.space_id)
        .collect();
    let mut allowed = Vec::new();
    for id in active {
        if allow_waiting_space_policy(state, transaction, caller, operation, id).await? {
            allowed.push(id);
        }
    }
    Ok(allowed)
}

pub(super) async fn allow_waiting_space_policy(
    state: &LibraryState,
    transaction: &DatabaseTransaction,
    caller: &Caller,
    operation: &'static str,
    space_id: Uuid,
) -> Result<bool, PersonRequestError> {
    Ok(state
        .allow_caller_policy(
            transaction,
            &CallContext {
                caller,
                operation: operation.into(),
                target: CallTarget::Space(&space_id.to_string()),
                space: None,
                person_add: None,
                new_agent: false,
                host_kind: None,
            },
        )
        .await?
        .is_ok())
}

pub(super) async fn session_start_space_allowed(
    state: &LibraryState,
    transaction: &DatabaseTransaction,
    caller: &Caller,
    space_id: &str,
) -> anyhow::Result<bool> {
    Ok(state
        .allow_caller_policy(
            transaction,
            &CallContext {
                caller,
                operation: SESSION_START_OPERATION.into(),
                target: CallTarget::Space(space_id),
                space: None,
                person_add: None,
                new_agent: false,
                host_kind: None,
            },
        )
        .await?
        .is_ok())
}

async fn waiting_requests(
    (handle, state): (OperationHandle<'_>, &LibraryState),
    caller: &Caller,
    allowed: &[Uuid],
    now: DateTime<Utc>,
) -> Result<(Vec<PersonRequestListItem>, u64, u64), PersonRequestError> {
    let reopened_gates = reopened_gates(
        handle.transaction(),
        GateScope::Tenant(&caller.tenant_id, None),
        now,
    )
    .await?;
    let repository = WaitingRequestRepository::builder()
        .now(now)
        .connection(handle.transaction())
        .tenant(caller.tenant_id.as_str())
        .person(caller.person_id())
        .access(WaitingAccess::EligibleSponsor)
        .reopened_gates(reopened_gates)
        .build();
    let outside = WaitingSelection {
        reach: (!allowed.is_empty()).then_some(SpaceReach::Outside(allowed)),
        ..Default::default()
    };
    let (elsewhere, _) = repository.head(&outside).await?;
    if allowed.is_empty() {
        return Ok((Vec::new(), 0, elsewhere));
    }
    let inside = WaitingSelection {
        reach: Some(SpaceReach::Inside(allowed)),
        ..Default::default()
    };
    let rows = repository
        .page(
            &inside,
            (WaitingRequestView::Waiting, WaitingRequestOrder::Oldest),
            None,
            state.settings().core.agents.waiting_considered,
        )
        .await?;
    let (readable, _) = repository.head(&inside).await?;
    let requests = project_requests_at(
        (handle, state),
        &caller.tenant_id,
        Some(caller),
        &rows,
        (RequestProjectionMode::Summary, now),
    )
    .await?;
    Ok((requests, readable, elsewhere))
}

pub(super) async fn waiting_words_input(
    settings: &LibrarySettings,
    transaction: &DatabaseTransaction,
    caller: &Caller,
    agent: &str,
) -> Result<ServerWordsInput, PersonRequestError> {
    let sponsor = PersonRepository::builder()
        .connection(transaction)
        .build()
        .by_id(&caller.tenant_id, caller.person_id())
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    let tenant = tenants_by_id(transaction, from_ref(&caller.tenant_id))
        .await
        .map_err(SpaceAccessError::from)?
        .remove(&caller.tenant_id)
        .ok_or(PersonRequestError::NotFound)?;
    Ok(ServerWordsInput::builder()
        .sponsor(sponsor.name)
        .agent(agent)
        .host(settings.web_base.trim_end_matches('/'))
        .namespace(tenant.slug)
        .namespace_id(caller.tenant_id.clone())
        .inbox_released(settings.released.contains(crate::INBOX_SURFACE))
        .build())
}

pub(crate) fn generic_waiting_sentence(
    host: &str,
    (namespace, namespace_id): (&str, &str),
    space_slug: Option<&str>,
    request_id: &str,
    key: Option<&str>,
) -> (String, String) {
    let host = host.trim_end_matches('/');
    let inbox = inbox_destination(host, namespace_id);
    let address = match (space_slug, key) {
        (Some(slug), Some(key)) => {
            format!("{}/requests/{key}", space_address(host, namespace, slug))
        }
        (Some(_), None) => inbox,
        (None, _) => inbox_with_request(&inbox, request_id),
    };
    let line = generic_request_notice(&address, PersonRequestStatus::Pending);
    (address, line)
}

pub(super) fn generic_request_notice(address: &str, status: PersonRequestStatus) -> String {
    let prefix = if status == PersonRequestStatus::Pending {
        "A request is waiting"
    } else {
        "A request has ended"
    };
    format!("{prefix} · open in Lorebay: {address}")
}

pub(in crate::domain) fn generic_suggestion_notice(address: &str, waiting: bool) -> String {
    let prefix = if waiting {
        "A suggestion is waiting"
    } else {
        "A suggestion has ended"
    };
    format!("{prefix} · open in Lorebay: {address}")
}

pub(super) fn worded_request(
    mut item: PersonRequestListItem,
    words: &ServerWordsInput,
    (generic, concealed): (bool, bool),
) -> (WaitingRequest, String) {
    let (address, _) = generic_waiting_sentence(
        &words.host,
        (&words.namespace, &words.namespace_id),
        item.space.as_ref().map(|space| space.slug.as_str()),
        &item.id,
        if concealed {
            Some(item.id.as_str())
        } else {
            item.key.as_deref()
        },
    );
    let line = if generic {
        generic_request_notice(&address, item.status)
    } else {
        let asker = item
            .requester_agent_name
            .clone()
            .unwrap_or_else(|| item.requested_by.clone());
        let origin = if item.kind == "achievement" && item.requester_agent_name.is_none() {
            item.waits_on.as_ref().map_or_else(
                || format!("asked by {asker}"),
                |owner| format!("waiting on {}", owner.name),
            )
        } else {
            format!("asked by {asker}")
        };
        let blocking = if item.blocking { " · blocking" } else { "" };
        let what = goal_decision(&item).unwrap_or_else(|| item.verb.clone());
        match (&item.space, &item.key) {
            (Some(space), Some(key)) => format!(
                "{} · {what} · {origin}{blocking} · request_id: {} · {address} · {key}",
                space.name, item.id
            ),
            _ => format!(
                "{what} · {origin}{blocking} · request_id: {} · {address}",
                item.id
            ),
        }
    };
    // An agent gets only the web address for what waits on its person.
    item.short_link = None;
    (
        WaitingRequest {
            request_id: item.id.clone(),
            address,
            request: (!generic).then_some(item),
        },
        line,
    )
}

/// Names the decider, so an agent that reads the line does not take the decision for its own.
fn goal_decision(item: &PersonRequestListItem) -> Option<String> {
    let change = item.goal_change?;
    let owner = &item.waits_on.as_ref()?.name;
    let goal = item.target.as_ref()?;
    let key = goal.key.as_deref()?;
    let named = if goal.title == key {
        key.to_owned()
    } else {
        format!("{key} {}", goal.title)
    };
    let subject = if change {
        "a change to"
    } else {
        "the proposed goal"
    };
    Some(format!("{owner} decides {subject} {named}"))
}

fn fill_waiting(
    candidates: impl IntoIterator<Item = (WaitingRequest, String)>,
    readable: u64,
    elsewhere: u64,
    agent: &str,
    tail: String,
) -> Result<AgentWaiting, PersonRequestError> {
    let mut tail = if tail.is_empty() {
        tail
    } else {
        format!(" {tail}")
    };
    if closing_lines(readable, elsewhere, agent, &tail)
        .join("\n")
        .chars()
        .count()
        >= WAITING_TEXT_LIMIT
    {
        tail.clear();
    }
    let count = if readable == 1 {
        "1 request waits on you:".into()
    } else {
        format!("{readable} requests wait on you:")
    };
    let mut lines = vec![count];
    let mut items = Vec::new();
    let mut more = readable;
    for (item, line) in candidates {
        let Some(remaining) = more.checked_sub(1) else {
            break;
        };
        let closing = closing_lines(remaining, elsewhere, agent, &tail);
        let candidate = lines
            .iter()
            .chain(once(&line))
            .chain(&closing)
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join("\n");
        if candidate.chars().count() >= WAITING_TEXT_LIMIT {
            break;
        }
        lines.push(line);
        items.push(item);
        more = remaining;
    }
    if items.is_empty() {
        lines.clear();
    }
    lines.extend(closing_lines(more, elsewhere, agent, &tail));
    let text = lines.join("\n");
    if text.chars().count() >= WAITING_TEXT_LIMIT {
        return Err(
            anyhow::anyhow!("Agent name exceeds the session-start waiting text limit").into(),
        );
    }
    Ok(AgentWaiting {
        text,
        items,
        more,
        elsewhere,
        arrival_floor_seq: 0,
    })
}

pub(super) fn closing_lines(more: u64, elsewhere: u64, agent: &str, tail: &str) -> Vec<String> {
    let mut lines = Vec::new();
    match more {
        0 => {}
        1 => lines.push(format!("1 more request waits on you.{tail}")),
        n => lines.push(format!("{n} more requests wait on you.{tail}")),
    }
    match elsewhere {
        0 => {}
        1 => lines.push(format!(
            "1 more request waits on you in a space {agent} hasn't joined.{tail}"
        )),
        n => lines.push(format!(
            "{n} more requests wait on you in spaces {agent} hasn't joined.{tail}"
        )),
    }
    lines
}
