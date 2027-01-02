use crate::domain::short_links::request_short_link;
use crate::domain::space_access::{READ_ROLES, check_space};
use crate::messages;
use sea_orm::{DatabaseTransaction, IntoActiveModel};
use serde_json::json;
use std::collections::HashMap;
use std::slice::from_ref;
use uuid::Uuid;

use super::confirmation;
use super::read::render;
use super::words::Names;
use super::{GoalError, GoalRequest, GoalWaiting};
use crate::domain::key::{KeyKind, format_key};
use crate::domain::people::people_with_former;
use crate::domain::person_request_events::request_event_metadata;
use crate::domain::request_arrivals::NewArrival;
use crate::domain::space_access::AuthorizedSpace;
use crate::entity::{space_goal, space_person_request};
use crate::operation::object_refs;
use crate::repository::PersonRequestRepository;
use crate::{Caller, LibraryState, REQUEST_CREATED, Write};

pub(super) async fn open(
    write: &mut Write<'_>,
    caller: &Caller,
    (goal, authorized): (&space_goal::Model, &AuthorizedSpace),
) -> Result<space_person_request::Model, GoalError> {
    let mut row = confirmation::new_request(write, caller, goal, (&[], 1)).await?;
    let previous: Vec<_> = requests(write.transaction(), &[goal.id])
        .await?
        .into_iter()
        .filter(|r| r.kind == "goal_proposal")
        .collect();
    row.target_version = previous.iter().map(|r| r.target_version).max().unwrap_or(1);
    if let Some(previous) = previous.first() {
        row.requested_by = previous.requested_by;
        row.requester_agent_id = previous.requester_agent_id;
    }
    row.kind = "goal_proposal".into();
    row.prompt = Some(format!("Proposed goal: {}", goal.title));
    let record = Box::pin(render(
        (write.transaction(), write.state(), caller),
        goal.clone(),
        authorized,
        None,
    ))
    .await?;
    row.values = Some(json!({"lines":lines(&record)}));
    PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .insert_many(vec![row.clone().into_active_model()])
        .await?;
    let draft = super::change::draft(write.transaction(), goal).await?;
    super::revise::store(write, caller, (goal, &row), (Some(&draft), None, "")).await?;
    write.queue_arrival(
        row.tenant_id,
        NewArrival::request(
            row.space_id,
            goal.owner_person_id,
            row.id,
            None,
            row.created_at,
        ),
    );
    let operation = write
        .current_operation()
        .ok_or_else(|| anyhow::anyhow!("Missing goal operation"))?;
    write.record_kind_metadata(
        operation,
        REQUEST_CREATED,
        &caller.tenant_id,
        (
            vec![object_refs("request", row.id, row.space_id)],
            request_event_metadata(&row, REQUEST_CREATED, false),
        ),
    );
    Ok(row)
}

pub(super) async fn requests(
    tx: &DatabaseTransaction,
    ids: &[Uuid],
) -> Result<Vec<space_person_request::Model>, GoalError> {
    Ok(PersonRequestRepository::builder()
        .connection(tx)
        .build()
        .goal_proposals(ids)
        .await?)
}

pub(super) fn waiting(row: &space_person_request::Model, owner: crate::PersonRef) -> GoalWaiting {
    GoalWaiting {
        needs: None,
        seen: None,
        check_id: None,
        request: GoalRequest {
            id: row.id,
            key: row
                .number
                .map(|n| format_key(KeyKind::Request, n))
                .unwrap_or_default(),
        },
        kind: "proposal".into(),
        waits_on: owner,
        since: super::words::api_time(row.created_at),
    }
}

pub(super) fn lines(goal: &super::Goal) -> Vec<String> {
    let mut lines = vec![
        format!("Title: {}", goal.title),
        format!("Outcome: {}", plain_text(&goal.terms.outcome)),
    ];
    if let Some(constraints) = &goal.terms.constraints {
        lines.push(format!("Constraints: {}", plain_text(constraints)));
    }
    for check in &goal.terms.checks {
        proposal_check_lines(&mut lines, check);
    }
    lines.push(format!(
        "Due: {}",
        goal.terms.deadline.as_deref().unwrap_or_default()
    ));
    lines.push(format!("Updates: {}", goal.terms.cadence));
    if let Some(budget) = &goal.terms.budget {
        lines.push(format!("Budget: {} {}", budget.amount, budget.unit));
        let words = plain_text(&budget.words);
        if !words.is_empty() {
            lines.push(format!("Budget words: {words}"));
        }
    }
    lines.extend(
        goal.terms
            .gates
            .iter()
            .map(|gate| format!("Ask {}: {}", gate.person.name, plain_text(&gate.wording))),
    );
    lines
}

fn plain_text(text: &super::GoalText) -> String {
    text.parts
        .iter()
        .map(|part| match part {
            super::GoalTextPart::Quoted { quoted, .. } => quoted.as_str(),
            super::GoalTextPart::Inferred { inferred } => inferred.as_str(),
        })
        .collect()
}

fn proposal_check_lines(lines: &mut Vec<String>, check: &super::GoalCheck) {
    lines.push(format!("{}: {}", check.key, plain_text(&check.wording)));
    if let Some(evidence) = &check.evidence_needed {
        lines.push(format!("{} evidence: {}", check.key, plain_text(evidence)));
    }
    match check.kind {
        super::GoalCheckKind::PassFail => {}
        super::GoalCheckKind::Target => {
            lines.push(format!("{} kind: target", check.key));
            if let Some(target) = &check.target {
                let direction = match target.direction {
                    super::GoalDirection::AtLeast => "at_least",
                    super::GoalDirection::AtMost => "at_most",
                };
                lines.push(format!(
                    "{} target: {}: {} → {} {} ({direction})",
                    check.key, target.name, target.baseline, target.target, target.unit
                ));
            }
        }
        super::GoalCheckKind::Judgment => {
            lines.push(format!("{} kind: judgment", check.key));
            if let Some(decider) = &check.decider {
                lines.push(format!(
                    "{} decider: {} ({})",
                    check.key, decider.name, decider.id
                ));
            }
        }
    }
}

pub(super) async fn views(
    (tx, state, caller): (&DatabaseTransaction, &LibraryState, &Caller),
    goals: &[space_goal::Model],
) -> Result<HashMap<Uuid, super::GoalProposed>, GoalError> {
    let ids: Vec<_> = goals
        .iter()
        .filter(|g| g.state == "proposed")
        .map(|g| g.id)
        .collect();
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let requests = requests(tx, &ids).await?;
    views_for_requests((tx, state, caller), goals, &requests).await
}

pub(super) async fn views_for_requests(
    (tx, state, caller): (&DatabaseTransaction, &LibraryState, &Caller),
    goals: &[space_goal::Model],
    requests: &[space_person_request::Model],
) -> Result<HashMap<Uuid, super::GoalProposed>, GoalError> {
    if !goals.iter().any(|goal| goal.state == "proposed") {
        return Ok(HashMap::new());
    }
    let agents: Vec<_> = requests
        .iter()
        .filter_map(|r| r.requester_agent_id)
        .collect();
    let spaces: Vec<_> = goals.iter().map(|g| g.space_id).collect();
    let agents =
        super::pursuit::named_agents((tx, state), &caller.tenant_id, &spaces, &agents, None)
            .await?;
    let people: Vec<_> = requests
        .iter()
        .map(|r| r.requested_by.to_string())
        .chain(goals.iter().map(|g| g.owner_person_id.to_string()))
        .collect();
    let names = people_with_former(tx, &caller.tenant_id, &people).await?;
    assemble_proposal_views(
        goals,
        requests,
        &agents,
        &names,
        (state.read_time(), caller),
    )
}

pub(super) fn views_from_cache(
    cache: &super::cache::GoalCache,
    caller: &Caller,
    goal: &space_goal::Model,
    requests: &[space_person_request::Model],
) -> Result<HashMap<Uuid, super::GoalProposed>, GoalError> {
    if goal.state != "proposed" {
        return Ok(HashMap::new());
    }
    let agent_ids: Vec<_> = requests
        .iter()
        .filter_map(|r| r.requester_agent_id)
        .collect();
    let agents = cache.named_agents_in_memory(None, &agent_ids)?;
    assemble_proposal_views(
        from_ref(goal),
        requests,
        &agents,
        &cache.people,
        (cache.read_time, caller),
    )
}

fn assemble_proposal_views(
    goals: &[space_goal::Model],
    requests: &[space_person_request::Model],
    agents: &HashMap<Uuid, super::GoalAgent>,
    names: &Names,
    (now, caller): (chrono::DateTime<chrono::Utc>, &Caller),
) -> Result<HashMap<Uuid, super::GoalProposed>, GoalError> {
    let mut views = HashMap::new();
    for request in requests.iter().rev().filter(|r| r.kind == "goal_proposal") {
        let Some(goal) = goals
            .iter()
            .find(|g| g.state == "proposed" && Some(g.id) == request.goal_id)
        else {
            continue;
        };
        let Some(agent) = request
            .requester_agent_id
            .and_then(|id| agents.get(&id))
            .cloned()
        else {
            continue;
        };
        let proposed = proposal_view(goal, request, agent, names, (now, caller))?;
        views.insert(goal.id, proposed);
    }
    Ok(views)
}

pub(in crate::domain) async fn detail(
    (handle, state, caller): (crate::OperationHandle<'_>, &LibraryState, &Caller),
    details: &mut crate::PersonRequestListItem,
) -> Result<(), crate::PersonRequestError> {
    let Some(target) = details
        .target
        .as_ref()
        .filter(|target| target.kind == "goal")
    else {
        return Ok(());
    };
    let row = crate::repository::GoalRepository::builder()
        .connection(handle.transaction())
        .build()
        .by_id(&target.id)
        .await?
        .ok_or(crate::PersonRequestError::NotFound)?;
    let authorized = check_space(
        crate::OperationAccess::Read(handle),
        caller,
        &row.space_id.to_string(),
        READ_ROLES,
    )
    .await?;
    let request = PersonRequestRepository::builder()
        .connection(handle.transaction())
        .build()
        .by_id(&details.id)
        .await?
        .ok_or(crate::PersonRequestError::NotFound)?;
    if request.kind == "goal_change" {
        return Box::pin(super::change_proposal::detail(
            (handle, state, caller),
            (&row, &authorized),
            (details, &request),
        ))
        .await
        .map_err(anyhow::Error::from)
        .map_err(Into::into);
    }
    let goal = Box::pin(render(
        (handle.transaction(), state, caller),
        row,
        &authorized,
        None,
    ))
    .await
    .map_err(anyhow::Error::from)?;
    if let Some(crate::RequestWords::Proposal(words)) = &mut details.words
        && let Some(proposal) = words.proposals.first_mut()
    {
        proposal.goal = Some(Box::new(goal));
    }
    Ok(())
}

pub(in crate::domain) async fn proposed_refusal(
    (tx, settings): (&DatabaseTransaction, &crate::LibrarySettings),
    goal: &space_goal::Model,
) -> Result<lorebay_messages::Message, GoalError> {
    let names = crate::people_names(
        tx,
        &goal.tenant_id.to_string(),
        &[goal.owner_person_id.to_string()],
    )
    .await?;
    let owner = names
        .get(&goal.owner_person_id.to_string())
        .cloned()
        .ok_or(GoalError::NotFound)?;
    let request = requests(tx, &[goal.id])
        .await?
        .into_iter()
        .find(|r| r.status == "pending");
    let at = request
        .and_then(|r| request_short_link(settings, &r.link_token))
        .map_or_else(String::new, |link| format!(" at {link}"));
    Ok(lorebay_messages::message!(
        messages,
        "goal-state-invalid-proposed",
        goal = lorebay_messages::Value::Text(super::change::goal_key(goal)),
        owner = lorebay_messages::Value::Text(owner),
        at = lorebay_messages::Value::Text(at)
    ))
}

fn proposal_view(
    goal: &space_goal::Model,
    request: &space_person_request::Model,
    agent: super::GoalAgent,
    names: &Names,
    (now, caller): (chrono::DateTime<chrono::Utc>, &Caller),
) -> Result<super::GoalProposed, GoalError> {
    let (name, former) = names
        .get(&request.requested_by.to_string())
        .cloned()
        .ok_or(GoalError::NotFound)?;
    let person = crate::PersonRef {
        id: request.requested_by,
        name,
        former,
    };
    let (owner, _) = names
        .get(&goal.owner_person_id.to_string())
        .ok_or(GoalError::NotFound)?;
    let age = super::read::doing_now_age(now, request.created_at);
    let by = super::GoalProposedBy { agent, person };
    Ok(super::GoalProposed {
        words: format!("{} · {age}", proposal_reason(&by)),
        by,
        versions: (2..=request.target_version).collect(),
        at: super::words::api_time(request.created_at),
        version: request.target_version,
        request: GoalRequest {
            id: request.id,
            key: request
                .number
                .map(|n| format_key(KeyKind::Request, n))
                .unwrap_or_default(),
        },
        not_started: (caller.is_agent() || caller.person_id() != goal.owner_person_id.to_string())
            .then(|| format!("Not started: agents wait until {owner} approves it.")),
    })
}

impl super::GoalProposed {
    pub(super) fn reason(&self) -> String {
        proposal_reason(&self.by)
    }
}

fn proposal_reason(by: &super::GoalProposedBy) -> String {
    format!("Proposed by {}'s {}", by.person.name, by.agent.label())
}
