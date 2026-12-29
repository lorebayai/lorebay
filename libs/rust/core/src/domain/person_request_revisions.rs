use std::collections::HashMap;

use lorebay_messages::message;
use lorebay_types::{CursorBinding, SortKey, sha256_hex};
use serde::Serialize;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_names::{agent_name, agent_names_for_caller};
use super::agent_waiting_list::audience_refusal;
use super::key::{ItemRef, KeyKind};
use super::knowledge::display_name_or_derived;
use super::pagination::{cursor_binding, decode_keyset, encode_keyset};
use super::people::people_names;
use super::person_requests::request_in_space;
use super::{Page, PageOptions, PersonRequest, PersonRequestError, PersonRequestPerson};
use crate::domain::stored::wire_time;
use crate::entity::{space_knowledge_proposal, space_knowledge_proposal_revision};
use crate::repository::{KnowledgeProposalRepository, KnowledgeProposalRevisionRepository};
use crate::{
    AgentIdentity, CallTarget, Caller, LibraryState, OperationHandle, RequestAudience, messages,
};

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RequestRevision {
    pub request_id: String,
    pub short_link: Option<String>,
    pub proposal_id: String,
    pub revision: i64,
    pub current: bool,
    pub author: PersonRequestPerson,
    pub agent: Option<AgentIdentity>,
    pub at: i64,
    pub remove: bool,
    pub rule: Option<bool>,
    pub path: Option<String>,
    pub name: Option<String>,
    pub clear_name: bool,
    pub summary: Option<String>,
    pub content: Option<String>,
    pub rationale: Option<String>,
    pub base_version: Option<i64>,
    pub base_path: Option<String>,
    pub base_name: Option<String>,
}

/// The proposal whose revisions are read, with the request it is in and that request's space.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ProposalRevisionsTarget<'a> {
    pub space: &'a str,
    pub request: &'a str,
    pub proposal_id: Option<&'a str>,
}

/// Lists a proposal's revisions, newest first, to anyone but a team bot who may read its request.
pub async fn list_request_revisions(
    state: &LibraryState,
    caller: &Caller,
    target: ProposalRevisionsTarget<'_>,
    options: PageOptions,
) -> Result<Page<RequestRevision>, PersonRequestError> {
    options.validate(state.settings().core.pages.largest)?;
    state
        .run_read(
            caller,
            "list_request_revisions",
            CallTarget::Space(target.space),
            async |handle| {
                // Asked first: a team bot learns nothing about a request, not even that it exists.
                let audience = state
                    .request_audience(handle.transaction(), caller)
                    .await
                    .map_err(audience_refusal)?;
                if audience == RequestAudience::SharedChannel {
                    return Err(PersonRequestError::NotFound);
                }
                let item = ItemRef::parse(KeyKind::Request, target.request);
                let (request, _) =
                    request_in_space((handle, state), caller, target.space, item).await?;
                let proposal = proposal_of(handle, &request, target.proposal_id).await?;
                revision_page(handle, caller, (&request, &proposal), &options).await
            },
        )
        .await
}

/// The revision the proposal holds now, as it is kept once another one supersedes it.
pub(super) fn revision_of(
    proposal: &space_knowledge_proposal::Model,
) -> space_knowledge_proposal_revision::Model {
    let (author_person_id, author_agent_id) = match proposal.revised_by {
        Some(person) => (person, proposal.reviser_agent_id),
        None => (proposal.requested_by, proposal.requester_agent_id),
    };
    space_knowledge_proposal_revision::Model {
        proposal_id: proposal.id,
        revision: proposal.revision,
        tenant_id: proposal.tenant_id,
        base_version: proposal.base_version,
        base_path: proposal.base_path.clone(),
        base_display_name: proposal.base_display_name.clone(),
        remove: proposal.action == "delete",
        rationale: proposal.rationale.clone(),
        clear_display_name: proposal.clear_display_name,
        new_path: proposal.new_path.clone(),
        new_display_name: proposal.new_display_name.clone(),
        new_summary: proposal.new_summary.clone(),
        new_content: proposal.new_content.clone(),
        new_rule: proposal.new_rule,
        author_person_id,
        author_agent_id,
        written_at: proposal.revised_at.unwrap_or(proposal.created_at),
    }
}

async fn proposal_of(
    handle: OperationHandle<'_>,
    request: &PersonRequest,
    proposal_id: Option<&str>,
) -> Result<space_knowledge_proposal::Model, PersonRequestError> {
    let Some(proposal_id) = proposal_id.filter(|id| !id.trim().is_empty()) else {
        return Err(PersonRequestError::Validation {
            field: "proposal_id",
            detail: message!(messages, "core-validation-failed-revision-proposal"),
        });
    };
    KnowledgeProposalRepository::builder()
        .connection(handle.transaction())
        .build()
        .by_id(proposal_id)
        .await?
        .filter(|row| row.request_id.to_string() == request.details.id)
        .ok_or(PersonRequestError::NotFound)
}

async fn revision_page(
    handle: OperationHandle<'_>,
    caller: &Caller,
    (request, proposal): (&PersonRequest, &space_knowledge_proposal::Model),
    options: &PageOptions,
) -> Result<Page<RequestRevision>, PersonRequestError> {
    if proposal.erased_at.is_some() {
        return Ok(Page {
            items: Vec::new(),
            next_cursor: None,
        });
    }
    let binding = revisions_binding(caller, request, proposal);
    let before = cursor_revision(options, &binding, proposal.id)?;
    let mut rows = Vec::from_iter(before.is_none().then(|| revision_of(proposal)));
    let wanted = options.page_size + 1 - rows.len() as u64;
    let kept = KnowledgeProposalRevisionRepository::builder()
        .connection(handle.transaction())
        .build()
        .before(proposal, before.unwrap_or(proposal.revision), wanted)
        .await?;
    rows.extend(kept);
    let has_more = rows.len() as u64 > options.page_size;
    rows.truncate(options.page_size as usize);
    let next_cursor = rows
        .last()
        .filter(|_| has_more)
        .map(|row| encode_keyset(&binding, SortKey::Integer(row.revision), proposal.id));
    Ok(Page {
        items: named_revisions(handle, caller, (request, proposal), rows).await?,
        next_cursor,
    })
}

// IDs alone, so the cursor outlasts a rename and never follows a slug to another space.
fn revisions_binding(
    caller: &Caller,
    request: &PersonRequest,
    proposal: &space_knowledge_proposal::Model,
) -> CursorBinding {
    let list = format!("{}:{}", request.details.id, proposal.id);
    cursor_binding(
        format!("request-revisions:{}", sha256_hex(&list)),
        1,
        caller,
    )
}

fn cursor_revision(
    options: &PageOptions,
    binding: &CursorBinding,
    proposal_id: Uuid,
) -> Result<Option<i64>, PersonRequestError> {
    let Some(position) = decode_keyset(
        binding,
        options.cursor.as_deref(),
        PersonRequestError::InvalidCursor,
    )?
    else {
        return Ok(None);
    };
    match position.sort_key {
        SortKey::Integer(revision) if revision > 0 && position.id == proposal_id => {
            Ok(Some(revision))
        }
        _ => Err(PersonRequestError::InvalidCursor),
    }
}

async fn named_revisions(
    handle: OperationHandle<'_>,
    caller: &Caller,
    (request, proposal): (&PersonRequest, &space_knowledge_proposal::Model),
    rows: Vec<space_knowledge_proposal_revision::Model>,
) -> Result<Vec<RequestRevision>, PersonRequestError> {
    let authors: Vec<String> = rows
        .iter()
        .map(|row| row.author_person_id.to_string())
        .collect();
    let people = people_names(handle.transaction(), &caller.tenant_id, &authors).await?;
    let agents = agent_names_for_caller(handle.transaction(), &[proposal.space_id], caller).await?;
    rows.into_iter()
        .map(|row| {
            let current = row.revision == proposal.revision;
            named_revision(row, current, (request, &people, &agents))
        })
        .collect()
}

fn named_revision(
    row: space_knowledge_proposal_revision::Model,
    current: bool,
    (request, people, agents): (
        &PersonRequest,
        &HashMap<String, String>,
        &HashMap<Uuid, String>,
    ),
) -> Result<RequestRevision, PersonRequestError> {
    let author = row.author_person_id.to_string();
    let author_name = people
        .get(&author)
        .ok_or_else(|| anyhow::anyhow!("Missing revision author"))?;
    let agent = row
        .author_agent_id
        .map(|id| {
            agent_name(agents, id).map(|name| AgentIdentity {
                id: id.to_string(),
                name,
            })
        })
        .transpose()?;
    let base_name = if current {
        request
            .details
            .proposals
            .iter()
            .find(|child| child.id == row.proposal_id.to_string())
            .and_then(|child| child.base_name.clone())
    } else {
        None
    }
    .or_else(|| {
        row.base_path
            .as_ref()
            .map(|path| display_name_or_derived(path, row.base_display_name.as_deref(), None))
    });
    Ok(RequestRevision {
        request_id: request.details.id.clone(),
        short_link: request.details.short_link.clone(),
        proposal_id: row.proposal_id.to_string(),
        revision: row.revision,
        current,
        author: PersonRequestPerson {
            id: author,
            name: author_name.clone(),
            former: false,
        },
        agent,
        at: wire_time(row.written_at),
        remove: row.remove,
        rule: row.new_rule,
        path: row.new_path,
        name: row.new_display_name,
        clear_name: row.clear_display_name,
        summary: row.new_summary,
        content: row.new_content,
        rationale: row.rationale,
        base_version: row.base_version,
        base_path: row.base_path,
        base_name,
    })
}
