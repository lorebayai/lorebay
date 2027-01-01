use lorebay_types::{Reference, encoded_record_url};
use sea_orm::DatabaseTransaction;
use uuid::Uuid;

use super::agent_files::check_attachment_access;
use super::goals::named_check;
use super::key::{ItemRef, KeyKind, parse_key};
use super::space_access::{READ_ROLES, check_space};
use super::space_files::FileAttachment;
use crate::entity::{space_agent_file, space_knowledge as entry};
use crate::operation::OperationAccess;
use crate::repository::{
    AgentFileRepository, GoalCheckRepository, GoalRepository, KnowledgeProposalRepository,
    KnowledgeRepository, PersonRequestRepository,
};
use crate::{AgentFileError, Caller, KnowledgeTarget, OperationHandle};

/// A file a person attached, named by its address under its check, entry or proposal.
pub(super) enum AttachedAddress<'a> {
    Check {
        goal: &'a str,
        check: &'a str,
        name: &'a str,
    },
    Entry {
        path: String,
        name: &'a str,
    },
    Proposal {
        path: String,
        request: &'a str,
        name: &'a str,
    },
}

struct Space<'a> {
    tx: &'a DatabaseTransaction,
    tenant: &'a str,
    id: Uuid,
}

impl<'a> AttachedAddress<'a> {
    pub(super) fn parse(address: &'a str) -> Option<Self> {
        let parts: Vec<&str> = address.split('/').collect();
        match parts.as_slice() {
            ["goals", goal, "checks", check, "files", name] => {
                Some(Self::Check { goal, check, name })
            }
            ["knowledge", path @ .., "proposals", request, "files", name]
                if !path.is_empty()
                    && (matches!(Reference::parse(request), Reference::Id(_))
                        || parse_key(KeyKind::Request, request).is_some()) =>
            {
                Some(Self::Proposal {
                    path: path.join("/"),
                    request,
                    name,
                })
            }
            ["knowledge", path @ .., "files", name] if !path.is_empty() => Some(Self::Entry {
                path: path.join("/"),
                name,
            }),
            _ => None,
        }
    }
}

/// The address [`AttachedAddress::parse`] reads back.
pub(super) fn attached_url(
    web_base: &str,
    space: [&str; 2],
    attached: &FileAttachment,
    name: &str,
) -> Option<String> {
    let mut path = Vec::new();
    match (&attached.goal, &attached.check, &attached.entry) {
        (Some(goal), Some(check), _) => path.extend(["goals", &goal.key, "checks", &check.key]),
        (_, _, Some(entry)) => {
            path.push("knowledge");
            path.extend(entry.path.split('/'));
            if let Some(proposal) = &attached.proposal {
                path.extend(["proposals", proposal.request_key.as_str()]);
            }
        }
        _ => return None,
    }
    path.extend(["files", name]);
    encoded_record_url(web_base, &space, &path)
}

pub(super) async fn attached_file_at(
    handle: OperationHandle<'_>,
    caller: &Caller,
    space: &str,
    address: AttachedAddress<'_>,
) -> Result<space_agent_file::Model, AgentFileError> {
    let access = check_space(OperationAccess::Read(handle), caller, space, READ_ROLES).await?;
    let space = Space {
        tx: handle.transaction(),
        tenant: &caller.tenant_id,
        id: access.space.id,
    };
    let file = match address {
        AttachedAddress::Check { goal, check, name } => {
            check_file(&space, goal, check, name).await?
        }
        AttachedAddress::Entry { path, name } => entry_file(&space, path, name).await?,
        AttachedAddress::Proposal {
            path,
            request,
            name,
        } => proposal_file(&space, path, request, name).await?,
    }
    .ok_or(AgentFileError::NotFound)?;
    let repository = AgentFileRepository::builder().connection(space.tx).build();
    check_attachment_access(&repository, (caller, access.role), &file).await?;
    Ok(file)
}

async fn check_file(
    space: &Space<'_>,
    goal: &str,
    check: &str,
    name: &str,
) -> Result<Option<space_agent_file::Model>, AgentFileError> {
    let goal = GoalRepository::builder()
        .connection(space.tx)
        .build()
        .by_space_and_number(space.id, goal)
        .await?
        .ok_or(AgentFileError::NotFound)?;
    let checks = GoalCheckRepository::builder()
        .connection(space.tx)
        .build()
        .for_goal(goal.id)
        .await?;
    let check = named_check(&checks, check).ok_or(AgentFileError::NotFound)?;
    Ok(AgentFileRepository::builder()
        .connection(space.tx)
        .build()
        .by_check_and_name((goal.tenant_id, check.id), name)
        .await?)
}

async fn entry_at(space: &Space<'_>, reference: String) -> Result<entry::Model, AgentFileError> {
    let repository = KnowledgeRepository::builder().connection(space.tx).build();
    let id = space.id.to_string();
    let target =
        KnowledgeTarget::from_reference(reference.clone()).map_err(|_| AgentFileError::NotFound)?;
    let current = repository.target(&id, &target, false).await?;
    if let Some(entry) = current.filter(|entry| entry.latest_version.is_some()) {
        return Ok(entry);
    }
    // An ID or a key that finds nothing is never tried as a path.
    let path = target.path.ok_or(AgentFileError::NotFound)?;
    repository
        .left_path(space.tenant, &id, &path)
        .await?
        .ok_or(AgentFileError::NotFound)
}

async fn entry_file(
    space: &Space<'_>,
    path: String,
    name: &str,
) -> Result<Option<space_agent_file::Model>, AgentFileError> {
    let entry = entry_at(space, path).await?;
    Ok(AgentFileRepository::builder()
        .connection(space.tx)
        .build()
        .by_entry_and_name((entry.tenant_id, entry.id), name)
        .await?)
}

/// The path only tells two changes of one request apart: the request's key names the proposal.
async fn proposal_file(
    space: &Space<'_>,
    path: String,
    request: &str,
    name: &str,
) -> Result<Option<space_agent_file::Model>, AgentFileError> {
    let request = PersonRequestRepository::builder()
        .connection(space.tx)
        .build()
        .read(
            &space.id.to_string(),
            ItemRef::parse(KeyKind::Request, request),
        )
        .await?
        .ok_or(AgentFileError::NotFound)?;
    let proposals = KnowledgeProposalRepository::builder()
        .connection(space.tx)
        .build()
        .children(&[request.id])
        .await?;
    let ids: Vec<_> = proposals.iter().map(|(proposal, _)| proposal.id).collect();
    let mut files = AgentFileRepository::builder()
        .connection(space.tx)
        .build()
        .by_proposals_and_name((request.tenant_id, &ids), name)
        .await?;
    if files.len() > 1 {
        files.retain(|file| {
            proposals.iter().any(|(proposal, entry)| {
                let named = proposal
                    .new_path
                    .as_deref()
                    .or_else(|| entry.as_ref().map(|entry| entry.path.as_str()));
                file.proposal_id == Some(proposal.id)
                    && named.is_some_and(|named| named.eq_ignore_ascii_case(&path))
            })
        });
    }
    Ok(files.into_iter().next())
}
