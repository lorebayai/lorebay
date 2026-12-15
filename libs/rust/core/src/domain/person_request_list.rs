use std::collections::{BTreeSet, HashMap};

use lorebay_types::{CursorBinding, SortKey, sha256_hex};
use serde::Serialize;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_names::agent_names;
use super::id::encode_task_id;
use super::key::{KeyKind, format_key};
use super::pagination::{cursor_binding, decode_keyset, encode_keyset};
use super::people::people_names;
use super::space_access::{READ_ROLES, SpaceRole, check_space, roles_in_spaces};
use super::spaces::SpaceIdentity;
use super::{
    Page, PageOptions, PersonRequestAction, PersonRequestError, PersonRequestFilters,
    PersonRequestStatus, TaskKeyword,
};
use crate::domain::stored::{valid_wire_time, wire_time};
use crate::entity::{
    space_agent_approval, space_knowledge as entry, space_knowledge_proposal as proposal,
    space_person_request, space_request_assignment as assignment,
};
use crate::operation::OperationAccess;
use crate::repository::{
    AgentApprovalRepository, KnowledgeProposalRepository, PersonRequestAfter,
    PersonRequestListRequest, PersonRequestRepository, RequestAssignmentRepository,
    SpaceRepository, TaskRepository, WaitingRequestRepository,
};
use crate::{CallTarget, Caller, LibraryState, OperationHandle};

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
    pub requester_agent_id: Option<String>,
    pub requester_agent_name: Option<String>,
    pub reviser_agent_id: Option<String>,
    pub reviser_agent_name: Option<String>,
    pub revised_by: Option<String>,
    pub revised_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outdated: Option<bool>,
    pub new_path: Option<String>,
    pub new_name: Option<String>,
    pub clear_name: bool,
    pub new_summary: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new_content: Option<String>,
    pub base_version: Option<i64>,
    pub base_path: Option<String>,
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
    pub cause: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent_join: Option<crate::AgentAdmission>,
    pub decisions: Vec<String>,
    pub kind: String,
    pub verb: String,
    pub space: SpaceIdentity,
    pub blocking: bool,
    pub agent_open_count: Option<i64>,
    pub task: Option<RequestTaskRef>,
    pub id: String,
    pub key: String,
    pub status: PersonRequestStatus,
    pub requested_by: String,
    pub requester_agent_id: Option<String>,
    pub requester_agent_name: Option<String>,
    pub waits_on: Option<PersonRequestPerson>,
    pub target: Option<PersonRequestEntry>,
    pub proposals: Vec<KnowledgeProposal>,
    pub assignments: Vec<RequestAssignment>,
    pub created_at: i64,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RequestTaskRef {
    pub task_id: String,
    pub key: String,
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
    let binding = cursor_binding(format!("requests:{}", sha256_hex(&scope)), 2, caller);
    let after = match decode_keyset(
        &binding,
        options.cursor.as_deref(),
        PersonRequestError::InvalidCursor,
    )? {
        Some(position) => match position.sort_key {
            SortKey::Text(value) => serde_json::from_str::<PersonRequestAfter>(&value)
                .ok()
                .filter(|value| value.number > 0 && valid_wire_time(value.created_at))
                .map(Some)
                .ok_or(PersonRequestError::InvalidCursor)?,
            _ => return Err(PersonRequestError::InvalidCursor),
        },
        None => None,
    };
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
                    .map(|row| request_cursor(&binding, row))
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
    if rows.is_empty() {
        return Ok(Vec::new());
    }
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
    let approvals = AgentApprovalRepository::builder()
        .connection(handle.transaction())
        .build()
        .for_requests(
            &rows
                .iter()
                .filter(|row| row.kind == "agent_join")
                .map(|row| row.id)
                .collect::<Vec<_>>(),
        )
        .await?;
    let people = projection_people(rows, &children, &assignments, &approvals);
    let names = people_names(handle.transaction(), &caller.tenant_id, &people).await?;
    let (spaces, roles, tasks) = projection_context(handle, caller, rows).await?;
    let agent_counts = request_agent_counts(handle, caller, rows).await?;
    let agents = agent_names(
        handle.transaction(),
        &rows.iter().map(|row| row.space_id).collect::<Vec<_>>(),
    )
    .await?;
    let projection = RequestProjection {
        approvals: &approvals,
        agents: &agents,
        children: &children,
        assignments: &assignments,
        names: &names,
        roles: &roles,
        spaces: &spaces,
        tasks: &tasks,
        agent_counts: &agent_counts,
        caller,
        mode,
    };
    rows.iter().map(|row| projection.parent(row)).collect()
}

fn projection_people(
    rows: &[space_person_request::Model],
    children: &[(proposal::Model, Option<entry::Model>)],
    assignments: &[assignment::Model],
    approvals: &[space_agent_approval::Model],
) -> Vec<String> {
    let mut people = Vec::new();
    for row in rows {
        people.extend([Some(row.requested_by), row.waits_on]);
    }
    for (child, _) in children {
        people.extend([Some(child.requested_by), child.revised_by, child.decided_by]);
    }
    for assignment in assignments {
        people.extend([assignment.from_person_id, assignment.to_person_id]);
    }
    people.extend(approvals.iter().map(|row| Some(row.person_id)));
    people
        .into_iter()
        .flatten()
        .map(|id| id.to_string())
        .collect()
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct RequestProjection<'a> {
    approvals: &'a [space_agent_approval::Model],
    agents: &'a HashMap<Uuid, String>,
    children: &'a [(proposal::Model, Option<entry::Model>)],
    assignments: &'a [assignment::Model],
    names: &'a HashMap<String, String>,
    roles: &'a HashMap<Uuid, Option<SpaceRole>>,
    spaces: &'a HashMap<Uuid, SpaceIdentity>,
    tasks: &'a HashMap<Uuid, RequestTaskRef>,
    agent_counts: &'a HashMap<(Uuid, Uuid), i64>,
    caller: &'a Caller,
    mode: RequestProjectionMode,
}

impl RequestProjection<'_> {
    fn parent(
        &self,
        row: &space_person_request::Model,
    ) -> Result<PersonRequestListItem, PersonRequestError> {
        let proposals = self.proposals(row)?;
        let history = self.history(row)?;
        let join = row.kind == "agent_join";
        let admission = self.join_admission(row);
        let may_decide = admission.as_ref().is_some_and(|join| {
            !self.caller.is_agent()
                && join
                    .waiting_on
                    .iter()
                    .any(|id| id == self.caller.person_id())
        });
        Ok(PersonRequestListItem {
            cause: row.cause.clone(),
            agent_join: admission,
            decisions: if may_decide {
                vec!["ok_agent".into(), "decline_agent".into()]
            } else {
                Vec::new()
            },
            kind: if join { "agent_join" } else { "proposal" }.into(),
            verb: if join { "approve" } else { "review" }.into(),
            space: self
                .spaces
                .get(&row.space_id)
                .cloned()
                .ok_or(PersonRequestError::NotFound)?,
            blocking: join && row.status == "pending",
            agent_open_count: row
                .requester_agent_id
                .as_ref()
                .filter(|_| {
                    !self.caller.is_agent()
                        && row.status == "pending"
                        && row.waits_on.map(|id| id.to_string()).as_deref()
                            == Some(self.caller.person_id())
                })
                .and_then(|agent| self.agent_counts.get(&(row.requested_by, *agent)).copied())
                .filter(|count| *count > 5),
            task: row.from_task_id.and_then(|id| self.tasks.get(&id).cloned()),
            id: row.id.to_string(),
            key: format_key(KeyKind::Request, row.number),
            status: PersonRequestStatus::try_from(row.status.as_str())?,
            requested_by: person_name(self.names, row.requested_by)?,
            requester_agent_id: row.requester_agent_id.map(|id| id.to_string()),
            requester_agent_name: row
                .requester_agent_id
                .and_then(|id| self.agents.get(&id).cloned()),
            waits_on: row.waits_on.map(|id| person(self.names, id)).transpose()?,
            target: (proposals.len() == 1).then(|| proposals[0].target.clone()),
            proposals,
            assignments: history,
            created_at: wire_time(row.created_at),
        })
    }

    fn proposals(
        &self,
        row: &space_person_request::Model,
    ) -> Result<Vec<KnowledgeProposal>, PersonRequestError> {
        self.children
            .iter()
            .filter(|(child, _)| child.request_id == row.id)
            .map(|(child, entry)| {
                let entry = entry
                    .as_ref()
                    .ok_or_else(|| anyhow::anyhow!("Proposal target is missing"))?;
                self.child(child, entry)
            })
            .collect::<Result<Vec<_>, PersonRequestError>>()
    }

    fn join_admission(&self, row: &space_person_request::Model) -> Option<crate::AgentAdmission> {
        let join = row.kind == "agent_join";
        let waiters: Vec<_> = self
            .approvals
            .iter()
            .filter(|approval| {
                approval.request_id == row.id
                    && approval.state == "pending"
                    && row.status == "pending"
            })
            .collect();
        join.then(|| crate::AgentAdmission {
            status: None,
            agent_id: row
                .requester_agent_id
                .map(|id| id.to_string())
                .unwrap_or_default(),
            space_id: row.space_id.to_string(),
            state: if row.status == "withdrawn" {
                "removed"
            } else if row.status == "pending" {
                "pending"
            } else if self
                .approvals
                .iter()
                .any(|approval| approval.request_id == row.id && approval.state == "declined")
            {
                "declined"
            } else {
                "active"
            }
            .into(),
            request: Some(row.id.to_string()),
            waiting_on: waiters
                .iter()
                .map(|approval| approval.person_id.to_string())
                .collect(),
        })
    }

    fn history(
        &self,
        row: &space_person_request::Model,
    ) -> Result<Vec<RequestAssignment>, PersonRequestError> {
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
        Ok(history)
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
                path: entry.path.clone(),
                title: super::knowledge::resolved_display_name(entry),
                version: entry.latest_version,
            },
            revision: child.revision,
            requested_by: person_name(self.names, child.requested_by)?,
            requester_agent_id: child.requester_agent_id.map(|id| id.to_string()),
            requester_agent_name: child
                .requester_agent_id
                .and_then(|id| self.agents.get(&id).cloned()),
            reviser_agent_id: child.reviser_agent_id.map(|id| id.to_string()),
            reviser_agent_name: child
                .reviser_agent_id
                .and_then(|id| self.agents.get(&id).cloned()),
            revised_by: child
                .revised_by
                .map(|id| person_name(self.names, id))
                .transpose()?,
            revised_at: child.revised_at.map(wire_time),
            outdated: pending.then_some(
                child.action != "create"
                    && (entry.latest_version != child.base_version
                        || Some(&entry.path) != child.base_path.as_ref()
                        || entry.display_name != child.base_display_name),
            ),
            new_path: child.new_path.clone(),
            new_name: child.new_display_name.clone(),
            clear_name: child.clear_display_name,
            new_summary: child.new_summary.clone(),
            new_content: (self.mode == RequestProjectionMode::Full)
                .then(|| child.new_content.clone())
                .flatten(),
            base_version: child.base_version,
            base_path: child.base_path.clone(),
            base_name: child.base_path.as_ref().map(|path| {
                super::knowledge::display_name_or_derived(path, child.base_display_name.as_deref())
            }),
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
        let role = self.roles.get(&child.space_id).copied().flatten();
        let can_decide = !self.caller.is_agent()
            && matches!(
                role,
                Some(SpaceRole::Owner | SpaceRole::Admin | SpaceRole::Contributor)
            );
        let can_approve = can_decide
            && (role != Some(SpaceRole::Contributor)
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
    binding: &CursorBinding,
    row: &space_person_request::Model,
) -> Result<String, PersonRequestError> {
    let position = serde_json::to_string(&PersonRequestAfter {
        created_at: wire_time(row.created_at),
        number: row.number,
    })
    .map_err(anyhow::Error::from)?;
    Ok(encode_keyset(binding, SortKey::Text(position), row.id))
}

type ProjectionContext = (
    HashMap<Uuid, SpaceIdentity>,
    HashMap<Uuid, Option<SpaceRole>>,
    HashMap<Uuid, RequestTaskRef>,
);

async fn request_agent_counts(
    handle: OperationHandle<'_>,
    caller: &Caller,
    rows: &[space_person_request::Model],
) -> Result<HashMap<(Uuid, Uuid), i64>, PersonRequestError> {
    let needed = !caller.is_agent()
        && rows.iter().any(|row| {
            row.status == "pending"
                && row.requester_agent_id.is_some()
                && row.waits_on.map(|id| id.to_string()).as_deref() == Some(caller.person_id())
        });
    if !needed {
        return Ok(HashMap::new());
    }
    Ok(WaitingRequestRepository::builder()
        .connection(handle.transaction())
        .tenant(caller.tenant_id.as_str())
        .person(caller.person_id())
        .build()
        .agent_counts()
        .await?)
}

async fn projection_context(
    handle: OperationHandle<'_>,
    caller: &Caller,
    rows: &[space_person_request::Model],
) -> Result<ProjectionContext, PersonRequestError> {
    let space_ids: Vec<Uuid> = rows
        .iter()
        .map(|row| row.space_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let spaces: HashMap<Uuid, SpaceIdentity> = SpaceRepository::builder()
        .connection(handle.transaction())
        .build()
        .current_identities(&space_ids)
        .await?
        .into_iter()
        .map(|(id, name, slug)| {
            (
                id,
                SpaceIdentity {
                    id: id.to_string(),
                    slug,
                    name,
                },
            )
        })
        .collect();
    if spaces.len() != space_ids.len() {
        return Err(anyhow::anyhow!("Space has no current identity").into());
    }
    let roles = if rows
        .iter()
        .all(|row| super::person_request_withdraw::asking_join(caller, row))
    {
        space_ids.iter().map(|id| (*id, None)).collect()
    } else {
        space_roles(handle, caller, &space_ids).await?
    };
    let tasks = request_task_refs(handle, rows).await?;
    Ok((spaces, roles, tasks))
}

async fn space_roles(
    handle: OperationHandle<'_>,
    caller: &Caller,
    space_ids: &[Uuid],
) -> Result<HashMap<Uuid, Option<SpaceRole>>, PersonRequestError> {
    let mut roles: HashMap<Uuid, Option<SpaceRole>> =
        space_ids.iter().map(|id| (*id, None)).collect();
    for (space, role) in roles_in_spaces(handle.transaction(), caller, space_ids).await? {
        roles.insert(space, Some(role));
    }
    Ok(roles)
}

async fn request_task_refs(
    handle: OperationHandle<'_>,
    rows: &[space_person_request::Model],
) -> Result<HashMap<Uuid, RequestTaskRef>, PersonRequestError> {
    let task_ids: Vec<Uuid> = rows
        .iter()
        .filter_map(|row| row.from_task_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let tasks: HashMap<Uuid, RequestTaskRef> = TaskRepository::builder()
        .connection(handle.transaction())
        .build()
        .by_ids(&task_ids)
        .await?
        .into_iter()
        .map(|task| {
            (
                task.id,
                RequestTaskRef {
                    task_id: encode_task_id(task.random_id),
                    key: format_key(KeyKind::Task, task.number),
                },
            )
        })
        .collect();
    if tasks.len() != task_ids.len() {
        return Err(PersonRequestError::NotFound);
    }
    Ok(tasks)
}
