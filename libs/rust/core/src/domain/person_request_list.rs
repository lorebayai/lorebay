use std::collections::HashMap;

use lorebay_types::{decode_cursor, encode_cursor, sha256_hex};
use serde::Serialize;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::domain::stored::{valid_wire_time, wire_time};
use crate::entity::{
    space_knowledge as entry, space_knowledge_proposal as proposal, space_person_request,
    space_request_assignment as assignment,
};
use crate::operation::OperationAccess;
use crate::repository::{
    KnowledgeProposalRepository, PersonRequestAfter, PersonRequestListRequest,
    PersonRequestRepository, RequestAssignmentRepository,
};
use crate::{CallTarget, Caller, LibraryState, OperationHandle};

use super::key::{KeyKind, format_key};
use super::people::people_names;
use super::space_access::{READ_ROLES, SpaceRole, check_space, role_in_space};
use super::{
    Page, PageOptions, PersonRequestAction, PersonRequestError, PersonRequestFilters,
    PersonRequestStatus, TaskKeyword,
};

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PersonRequestEntry {
    pub kind: String,
    pub id: String,
    pub key: String,
    pub path: String,
    pub title: String,
    pub version: Option<i64>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PersonRequestPerson {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RequestAssignment {
    pub from: Option<PersonRequestPerson>,
    pub to: Option<PersonRequestPerson>,
    pub cause: String,
    pub at: i64,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct KnowledgeProposal {
    pub id: String,
    pub action: PersonRequestAction,
    pub status: PersonRequestStatus,
    pub target: PersonRequestEntry,
    pub revision: i64,
    pub requested_by: String,
    pub requester_agent_name: Option<String>,
    pub reviser_agent_name: Option<String>,
    pub revised_by: Option<String>,
    pub revised_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outdated: Option<bool>,
    pub new_name: Option<String>,
    pub new_summary: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new_content: Option<String>,
    pub base_version: Option<i64>,
    pub base_name: Option<String>,
    pub decided_by: Option<String>,
    pub decided_at: Option<i64>,
    pub reject_reason: Option<String>,
    pub decisions: Vec<String>,
    pub created_at: i64,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PersonRequestListItem {
    pub id: String,
    pub key: String,
    pub status: PersonRequestStatus,
    pub requested_by: String,
    pub requester_agent_name: Option<String>,
    pub waits_on: Option<PersonRequestPerson>,
    pub target: Option<PersonRequestEntry>,
    pub proposals: Vec<KnowledgeProposal>,
    pub assignments: Vec<RequestAssignment>,
    pub created_at: i64,
}

pub async fn list_person_requests(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    options: PageOptions,
    filters: PersonRequestFilters,
) -> Result<Page<PersonRequestListItem>, PersonRequestError> {
    options.validate()?;
    let keyword = filters.keyword.as_ref().map(TaskKeyword::as_str);
    let scope =
        serde_json::to_string(&(space, filters.status, keyword)).map_err(anyhow::Error::from)?;
    let version = format!("requests-v2:{}", sha256_hex(&scope));
    let after = options
        .cursor
        .as_ref()
        .map(|cursor| {
            decode_cursor(&version, caller.person_id(), cursor)
                .and_then(|value| serde_json::from_str::<PersonRequestAfter>(&value).ok())
                .filter(|value| value.number > 0 && valid_wire_time(value.created_at))
                .ok_or(PersonRequestError::InvalidCursor)
        })
        .transpose()?;
    state
        .run_read(
            caller,
            "list_requests",
            CallTarget::Space(space),
            async |handle| {
                let space =
                    check_space(OperationAccess::Read(handle), caller, space, READ_ROLES).await?;
                let mut rows = PersonRequestRepository::builder()
                    .connection(handle.transaction())
                    .build()
                    .list(PersonRequestListRequest {
                        space: &space.space.id.to_string(),
                        status: filters.status.map(PersonRequestStatus::as_str),
                        keyword,
                        after,
                        limit: options.page_size + 1,
                    })
                    .await?;
                let more = rows.len() > options.page_size as usize;
                rows.truncate(options.page_size as usize);
                let next_cursor = rows
                    .last()
                    .filter(|_| more)
                    .map(|row| request_cursor(&version, caller, row))
                    .transpose()?;
                Ok(Page {
                    items: project_requests(handle, caller, &rows, RequestProjectionMode::Summary)
                        .await?,
                    next_cursor,
                })
            },
        )
        .await
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RequestProjectionMode {
    Full,
    Summary,
}

pub(super) async fn project_requests(
    handle: OperationHandle<'_>,
    caller: &Caller,
    rows: &[space_person_request::Model],
    mode: RequestProjectionMode,
) -> Result<Vec<PersonRequestListItem>, PersonRequestError> {
    let Some(first) = rows.first() else {
        return Ok(Vec::new());
    };
    let ids: Vec<_> = rows.iter().map(|row| row.id).collect();
    let children = KnowledgeProposalRepository::builder()
        .connection(handle.transaction())
        .build()
        .children(&ids)
        .await?;
    let assignments = RequestAssignmentRepository::builder()
        .connection(handle.transaction())
        .build()
        .for_requests(&ids)
        .await?;
    let mut people = Vec::new();
    for row in rows {
        people.extend([Some(row.requested_by), row.waits_on]);
    }
    for (child, _) in &children {
        people.extend([Some(child.requested_by), child.revised_by, child.decided_by]);
    }
    for assignment in &assignments {
        people.extend([assignment.from_person_id, assignment.to_person_id]);
    }
    let names = people_names(
        handle.transaction(),
        &caller.tenant_id,
        &people
            .into_iter()
            .flatten()
            .map(|id| id.to_string())
            .collect::<Vec<_>>(),
    )
    .await?;
    let role = role_in_space(handle.transaction(), caller, &first.space_id.to_string()).await?;
    let projection = RequestProjection {
        children: &children,
        assignments: &assignments,
        names: &names,
        role,
        caller,
        mode,
    };
    rows.iter().map(|row| projection.parent(row)).collect()
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct RequestProjection<'a> {
    children: &'a [(proposal::Model, Option<entry::Model>)],
    assignments: &'a [assignment::Model],
    names: &'a HashMap<String, String>,
    role: Option<SpaceRole>,
    caller: &'a Caller,
    mode: RequestProjectionMode,
}

impl RequestProjection<'_> {
    fn parent(
        &self,
        row: &space_person_request::Model,
    ) -> Result<PersonRequestListItem, PersonRequestError> {
        let proposals = self
            .children
            .iter()
            .filter(|(child, _)| child.request_id == row.id)
            .map(|(child, entry)| {
                let entry = entry
                    .as_ref()
                    .ok_or_else(|| anyhow::anyhow!("Proposal target is missing"))?;
                self.child(child, entry)
            })
            .collect::<Result<Vec<_>, PersonRequestError>>()?;
        let history = self
            .assignments
            .iter()
            .filter(|assignment| assignment.request_id == row.id)
            .map(|assignment| {
                Ok(RequestAssignment {
                    from: assignment
                        .from_person_id
                        .map(|id| person(self.names, id))
                        .transpose()?,
                    to: assignment
                        .to_person_id
                        .map(|id| person(self.names, id))
                        .transpose()?,
                    cause: assignment.cause.clone(),
                    at: wire_time(assignment.created_at),
                })
            })
            .collect::<Result<_, PersonRequestError>>()?;
        Ok(PersonRequestListItem {
            id: row.id.to_string(),
            key: format_key(KeyKind::Request, row.number),
            status: PersonRequestStatus::try_from(row.status.as_str())?,
            requested_by: person_name(self.names, row.requested_by)?,
            requester_agent_name: row.requester_agent_name.clone(),
            waits_on: row.waits_on.map(|id| person(self.names, id)).transpose()?,
            target: (proposals.len() == 1).then(|| proposals[0].target.clone()),
            proposals,
            assignments: history,
            created_at: wire_time(row.created_at),
        })
    }

    fn child(
        &self,
        child: &proposal::Model,
        entry: &entry::Model,
    ) -> Result<KnowledgeProposal, PersonRequestError> {
        let pending = child.status == "pending";
        Ok(KnowledgeProposal {
            id: child.id.to_string(),
            action: proposal_action(&child.action)?,
            status: PersonRequestStatus::try_from(child.status.as_str())?,
            target: PersonRequestEntry {
                kind: "entry".to_owned(),
                id: entry.id.to_string(),
                key: format_key(KeyKind::Knowledge, entry.number),
                path: entry.name.clone(),
                title: entry.name.clone(),
                version: entry.latest_version,
            },
            revision: child.revision,
            requested_by: person_name(self.names, child.requested_by)?,
            requester_agent_name: child.requester_agent_name.clone(),
            reviser_agent_name: child.reviser_agent_name.clone(),
            revised_by: child
                .revised_by
                .map(|id| person_name(self.names, id))
                .transpose()?,
            revised_at: child.revised_at.map(wire_time),
            outdated: pending.then_some(
                child.action != "create"
                    && (entry.latest_version != child.base_version
                        || Some(&entry.name) != child.base_name.as_ref()),
            ),
            new_name: child.new_name.clone(),
            new_summary: child.new_summary.clone(),
            new_content: (self.mode == RequestProjectionMode::Full)
                .then(|| child.new_content.clone())
                .flatten(),
            base_version: child.base_version,
            base_name: child.base_name.clone(),
            decided_by: child
                .decided_by
                .map(|id| person_name(self.names, id))
                .transpose()?,
            decided_at: child.decided_at.map(wire_time),
            reject_reason: child.reject_reason.clone(),
            decisions: self.decisions(child),
            created_at: wire_time(child.created_at),
        })
    }

    fn decisions(&self, child: &proposal::Model) -> Vec<String> {
        let can_decide = self.caller.agent_name.is_none()
            && matches!(
                self.role,
                Some(SpaceRole::Owner | SpaceRole::Admin | SpaceRole::Contributor)
            );
        let can_approve = can_decide
            && (self.role != Some(SpaceRole::Contributor)
                || child.requested_by.to_string() != self.caller.person_id);
        let mut decisions = Vec::new();
        if child.status == "pending" && can_approve {
            decisions.push("approve".to_owned());
        }
        if child.status == "pending" && can_decide {
            decisions.push("decline".to_owned());
        }
        decisions
    }
}

fn person_name(names: &HashMap<String, String>, id: Uuid) -> Result<String, PersonRequestError> {
    names
        .get(&id.to_string())
        .cloned()
        .ok_or_else(|| anyhow::anyhow!("Person name is missing").into())
}
pub(super) fn person(
    names: &HashMap<String, String>,
    id: Uuid,
) -> Result<PersonRequestPerson, PersonRequestError> {
    Ok(PersonRequestPerson {
        id: id.to_string(),
        name: person_name(names, id)?,
    })
}
fn proposal_action(action: &str) -> Result<PersonRequestAction, PersonRequestError> {
    match action {
        "create" => Ok(PersonRequestAction::Create),
        "change" => Ok(PersonRequestAction::Change),
        "delete" => Ok(PersonRequestAction::Delete),
        _ => Err(anyhow::anyhow!("Invalid proposal action").into()),
    }
}

fn request_cursor(
    version: &str,
    caller: &Caller,
    row: &space_person_request::Model,
) -> Result<String, PersonRequestError> {
    let position = serde_json::to_string(&PersonRequestAfter {
        created_at: wire_time(row.created_at),
        number: row.number,
    })
    .map_err(anyhow::Error::from)?;
    Ok(encode_cursor(version, caller.person_id(), &position))
}
