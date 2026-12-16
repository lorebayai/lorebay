use std::collections::{BTreeSet, HashMap};

use sea_orm::{DatabaseTransaction, DbErr};
use serde::Serialize;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::domain::stored::wire_time;
use crate::entity::{space_person_request, space_request_assignment, space_task};
use crate::repository::{PersonRequestRepository, RequestAssignmentRepository, TaskRepository};
use crate::{CallTarget, Caller, LibraryState};

use super::key::{KeyKind, format_key};
use super::people::people_names;
use super::person_request_list::person as named_person;
use super::{PersonRequestError, PersonRequestPerson};

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RequestArrival {
    pub id: String,
    pub kind: String,
    pub request_id: String,
    pub key: String,
    pub words: String,
    pub at: i64,
    pub waits_on: Option<PersonRequestPerson>,
}

/// The asking agent's latest passing-on facts in spaces it can still read; stable IDs allow a lost response to be replayed.
pub async fn request_arrivals(
    state: &LibraryState,
    caller: &Caller,
) -> Result<Vec<RequestArrival>, PersonRequestError> {
    let agent = caller.agent()?;
    state
        .run_read(
            caller,
            "get_request_arrivals",
            CallTarget::None,
            async |handle| {
                handle
                    .check_live_tenant(&caller.tenant_id)
                    .await
                    .map_err(super::SpaceAccessError::from)?;
                load_request_arrivals(handle.transaction(), caller, agent).await
            },
        )
        .await
}

async fn load_request_arrivals(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    agent: &str,
) -> Result<Vec<RequestArrival>, PersonRequestError> {
    let requests = PersonRequestRepository::builder()
        .connection(transaction)
        .build()
        .asked_by_agent(&caller.tenant_id, &caller.person_id, agent)
        .await?;
    if requests.is_empty() {
        return Ok(Vec::new());
    }
    let tasks = request_tasks(transaction, &requests).await?;
    let requests: Vec<_> = requests
        .into_iter()
        .filter(|request| {
            let task = request.from_task_id.and_then(|id| tasks.get(&id));
            arrival_reaches_session(task, caller)
        })
        .collect();
    if requests.is_empty() {
        return Ok(Vec::new());
    }
    let ids: Vec<_> = requests.iter().map(|request| request.id).collect();
    let assignments = RequestAssignmentRepository::builder()
        .connection(transaction)
        .build()
        .for_requests(&ids)
        .await?;
    let mut latest = HashMap::new();
    for assignment in assignments {
        latest.insert(assignment.request_id, assignment);
    }
    let names = people_names(
        transaction,
        &caller.tenant_id,
        &latest
            .values()
            .flat_map(|assignment| [assignment.from_person_id, assignment.to_person_id])
            .flatten()
            .map(|id| id.to_string())
            .collect::<Vec<_>>(),
    )
    .await?;
    let mut arrivals = Vec::new();
    for request in requests {
        let Some(assignment) = latest.remove(&request.id) else {
            continue;
        };
        arrivals.push(arrival(&request, &assignment, &names)?);
    }
    arrivals.sort_by(|left, right| (left.at, &left.id).cmp(&(right.at, &right.id)));
    Ok(arrivals)
}

fn arrival(
    request: &space_person_request::Model,
    assignment: &space_request_assignment::Model,
    names: &HashMap<String, String>,
) -> Result<RequestArrival, PersonRequestError> {
    let waits_on = assignment
        .to_person_id
        .map(|id| named_person(names, id))
        .transpose()?;
    let from = assignment
        .from_person_id
        .map(|id| named_person(names, id))
        .transpose()?;
    let key = format_key(
        KeyKind::Request,
        request
            .number
            .ok_or_else(|| anyhow::anyhow!("Space request is missing its number"))?,
    );
    let words = passing_words(&key, from.as_ref(), waits_on.as_ref(), &assignment.cause);
    Ok(RequestArrival {
        id: assignment.id.to_string(),
        kind: "handoff".to_owned(),
        request_id: request.id.to_string(),
        key,
        words,
        at: wire_time(assignment.created_at),
        waits_on,
    })
}

fn passing_words(
    key: &str,
    from: Option<&PersonRequestPerson>,
    to: Option<&PersonRequestPerson>,
    cause: &str,
) -> String {
    let previous = from.map_or("the previous waiter", |person| person.name.as_str());
    let reason = match cause {
        "role_changed" => "their space role changed",
        "member_removed" => "they were removed from the space",
        "member_left" => "they left the space",
        "person_removed" => "they were removed from the org",
        "person_left" => "they left the org",
        _ => cause,
    };
    if let Some(person) = to {
        format!(
            "{key} passed to {} from {previous}: {reason}. It now waits on {}.",
            person.name, person.name
        )
    } else {
        format!(
            "{key} is unassigned after {previous}'s departure: no Owner remains. Its proposals stay open."
        )
    }
}

async fn request_tasks(
    transaction: &DatabaseTransaction,
    requests: &[space_person_request::Model],
) -> Result<HashMap<Uuid, space_task::Model>, DbErr> {
    let task_ids: Vec<_> = requests
        .iter()
        .filter_map(|request| request.from_task_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let tasks = TaskRepository::builder()
        .connection(transaction)
        .build()
        .by_ids(&task_ids)
        .await?;
    Ok(tasks.into_iter().map(|task| (task.id, task)).collect())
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
