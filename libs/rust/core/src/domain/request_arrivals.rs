use std::collections::HashMap;

use serde::Serialize;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::domain::stored::wire_time;
use crate::entity::{space_person_request, space_request_assignment};
use crate::repository::{PersonRequestRepository, RequestAssignmentRepository};
use crate::{CallTarget, Caller, LibraryState};

use super::key::{KeyKind, format_key};
use super::people::people_names;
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
        .run_read(caller, "list_requests", CallTarget::None, async |handle| {
            handle
                .check_live_tenant(&caller.tenant_id)
                .await
                .map_err(super::SpaceAccessError::from)?;
            let requests = PersonRequestRepository::builder()
                .connection(handle.transaction())
                .build()
                .asked_by_agent(&caller.tenant_id, &caller.person_id, agent)
                .await?;
            let ids: Vec<_> = requests.iter().map(|request| request.id).collect();
            let assignments = RequestAssignmentRepository::builder()
                .connection(handle.transaction())
                .build()
                .for_requests(&ids)
                .await?;
            let mut latest = HashMap::new();
            for assignment in assignments
                .into_iter()
                .filter(|assignment| assignment.from_person_id.is_some())
            {
                latest.insert(assignment.request_id, assignment);
            }
            let names = people_names(
                handle.transaction(),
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
        })
        .await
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
    let key = format_key(KeyKind::Request, request.number);
    let words = passing_words(
        &key,
        from.as_ref(),
        waits_on.as_ref(),
        &assignment.cause,
        &request.status,
    );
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

fn named_person(
    names: &HashMap<String, String>,
    id: Uuid,
) -> Result<PersonRequestPerson, PersonRequestError> {
    Ok(PersonRequestPerson {
        id: id.to_string(),
        name: names
            .get(&id.to_string())
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("A passing-on person is missing"))?,
    })
}

fn passing_words(
    key: &str,
    from: Option<&PersonRequestPerson>,
    to: Option<&PersonRequestPerson>,
    cause: &str,
    state: &str,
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
    let mut words = if let Some(person) = to {
        format!("{key} passed to {} from {previous}: {reason}.", person.name)
    } else {
        format!("{key} is unassigned after {previous}'s departure: no Owner remains.")
    };
    if state == "resolved" {
        words.push_str(" The request has since resolved.");
    } else if let Some(person) = to {
        words.push_str(&format!(" It now waits on {}.", person.name));
    } else {
        words.push_str(" Its proposals stay open.");
    }
    words
}
