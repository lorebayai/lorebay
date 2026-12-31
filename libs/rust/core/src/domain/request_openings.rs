use std::collections::{BTreeSet, HashMap, HashSet};
use std::slice::from_ref;

use lorebay_types::Surface;
use sea_orm::{DatabaseTransaction, IntoActiveModel, Set};
use uuid::Uuid;

use super::knowledge_diff::find_content_version;
use super::knowledge_hash::proposal_hash;
use super::knowledge_held_edit as held_edit;
use super::knowledge_proposals::proposal_viewable;
use super::person_request_list::{
    PersonRequestListItem, computed_requests, project_picks, reopen_voided_proposals,
};
use super::request_decide::{ReaderWrite, event_parts, lock_for_reader, open_request_spaces};
use super::space_state::open_spaces_for;
use super::stored::{require_stored_id, stored_id, stored_time};
use super::{
    PersonRequest, PersonRequestError, PersonRequestStatus, SpaceAccessError, TaskAccessError,
    TaskError, TaskRead, TaskState, TenantError,
};
use crate::entity::{space_knowledge as entry, space_knowledge_proposal as proposal};
use crate::repository::{
    KnowledgeProposalRepository, KnowledgeProposalViewRepository, KnowledgeVersionRepository,
    PersonRequestRepository, TaskRepository,
};
use crate::{ActorChannel, Caller, LibraryState, SpaceEntry, SpaceRole, Write, WriteOperation};

/// The web's opened signal: a read may carry `opening` only where this is released.
pub const OPENED_SIGNAL_SURFACE: Surface = Surface("opened_signal");

/// Records that the person a pending request waits on opened it. Only their first opening is stored.
pub async fn record_request_opening_if_needed(
    state: &LibraryState,
    caller: &Caller,
    request: &PersonRequest,
    opening: Option<Uuid>,
) -> Result<(), PersonRequestError> {
    if !counts_as_opening(caller, opening) || !awaits_opening(caller, &request.details) {
        return Ok(());
    }
    let id = request.details.id.as_str();
    match state
        .run_retrying_write(async move |write| {
            record_request_opening(write, caller, id, opening).await
        })
        .await
    {
        Err(PersonRequestError::NotFound) => Ok(()),
        Err(PersonRequestError::Access(error)) if ends_quietly(&error) => Ok(()),
        result => result,
    }
}

/// Records views for each viewable proposal in an open Knowledge request read by a person.
pub async fn record_proposal_views_if_needed(
    state: &LibraryState,
    caller: &Caller,
    request: &mut PersonRequest,
) -> Result<(), PersonRequestError> {
    if caller.is_agent()
        || request.details.kind != "proposal"
        || request.details.status != PersonRequestStatus::Pending
        || request.details.proposals.is_empty()
    {
        return Ok(());
    }
    let candidates: HashMap<Uuid, String> = request
        .details
        .proposals
        .iter()
        .filter(|proposal| {
            proposal.viewed != Some(true)
                && proposal
                    .decisions
                    .iter()
                    .any(|decision| decision.operation == "approve_knowledge")
        })
        .filter_map(|proposal| {
            Uuid::parse_str(&proposal.id)
                .ok()
                .map(|id| (id, proposal.hash.clone()))
        })
        .collect();
    if candidates.is_empty() {
        return Ok(());
    }
    let id = request.details.id.as_str();
    let upserted = match state
        .run_retrying_write(async move |write| {
            record_proposal_views(write, caller, id, &candidates).await
        })
        .await
    {
        Err(PersonRequestError::NotFound) => return Ok(()),
        Err(PersonRequestError::Access(error)) if ends_quietly(&error) => return Ok(()),
        result => result?,
    };
    for proposal in &mut request.details.proposals {
        if Uuid::parse_str(&proposal.id).is_ok_and(|id| upserted.contains(&id)) {
            proposal.viewed = Some(true);
        }
    }
    Ok(())
}

async fn record_proposal_views(
    write: &mut Write<'_>,
    caller: &Caller,
    request: &str,
    candidates: &HashMap<Uuid, String>,
) -> Result<HashSet<Uuid>, PersonRequestError> {
    write.begin_side_write(caller, WriteOperation::ViewKnowledge)?;
    let discovered = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .read_in_tenant(&caller.tenant_id, request)
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    let (row, role) =
        lock_for_reader(write, caller, (&discovered, request), ReaderWrite::Opening).await?;
    let entry = role.map_or(SpaceEntry::Other, SpaceEntry::Target);
    open_request_spaces(write, &row, entry, None).await?;
    let Some(role) = role else {
        write.finish_without_record();
        return Ok(HashSet::new());
    };
    let now = stored_time(write.now_millis()?)?;
    let (holds, picks) = project_picks(
        write.transaction(),
        &[row.id],
        now.with_timezone(&chrono::Utc),
    )
    .await?;
    let Some(row) = computed_requests(write.transaction(), from_ref(&row), &holds, &picks)
        .await?
        .pop()
        .filter(|row| row.status == "pending" && row.kind == "knowledge")
    else {
        write.finish_without_record();
        return Ok(HashSet::new());
    };
    let person_id = require_stored_id(caller.person_id())?;
    let mut children = KnowledgeProposalRepository::builder()
        .connection(write.transaction())
        .build()
        .children(&[row.id])
        .await?;
    reopen_voided_proposals(&mut children, &holds, &picks)?;
    let views = matching_proposal_views(
        write.transaction(),
        caller,
        (role, person_id, row.reverses_decision),
        candidates,
        &children,
    )
    .await?;
    if !views.is_empty() {
        KnowledgeProposalViewRepository::builder()
            .connection(write.transaction())
            .build()
            .upsert((row.tenant_id, person_id), &views, now)
            .await?;
    }
    write.finish_without_record();
    Ok(views.into_iter().map(|(id, _)| id).collect())
}

async fn matching_proposal_views<'a>(
    tx: &DatabaseTransaction,
    caller: &Caller,
    (role, person_id, reverses_decision): (SpaceRole, Uuid, Option<Uuid>),
    candidates: &'a HashMap<Uuid, String>,
    children: &[(proposal::Model, Option<entry::Model>)],
) -> Result<Vec<(Uuid, &'a str)>, PersonRequestError> {
    let mut eligible = Vec::new();
    let mut pairs = BTreeSet::new();
    for (child, entry) in children {
        let Some(entry) = entry.as_ref() else {
            continue;
        };
        let Some(hash) = candidates.get(&child.id) else {
            continue;
        };
        let seen = held_edit::seen(child, Some(caller), Some(entry));
        if !proposal_viewable(role, person_id, &seen, entry, reverses_decision) {
            continue;
        }
        if seen.action != "delete"
            && let Some(version) = seen.base_version
        {
            pairs.insert((seen.knowledge_id, version));
        }
        eligible.push((seen, entry, hash.as_str()));
    }
    let versions = if pairs.is_empty() {
        Vec::new()
    } else {
        KnowledgeVersionRepository::builder()
            .connection(tx)
            .build()
            .by_pairs(&pairs.into_iter().collect::<Vec<_>>())
            .await?
    };
    let mut views = Vec::new();
    for (seen, entry, hash) in eligible {
        let base_version = (seen.action != "delete")
            .then(|| find_content_version(&versions, seen.knowledge_id, seen.base_version))
            .flatten();
        if proposal_hash(&seen, entry, base_version)? != hash {
            continue;
        }
        views.push((seen.id, hash));
    }
    Ok(views)
}

/// Records that a failed task's sponsor opened it. Only the first opening is stored.
pub async fn record_task_opening_if_needed(
    state: &LibraryState,
    caller: &Caller,
    read: &TaskRead,
    opening: Option<Uuid>,
) -> Result<(), TaskError> {
    let task = &read.task;
    if !counts_as_opening(caller, opening)
        || task.state != TaskState::Failed
        || task.agent_id.is_none()
        || task.person_id != caller.person_id()
    {
        return Ok(());
    }
    // The public ID is the row's `random_id`, not its primary key.
    let row = state
        .run_server_read(async |handle| {
            let row = TaskRepository::builder()
                .connection(handle.transaction())
                .build()
                .by_random_id(task.task_id.expose())
                .await?;
            Ok::<_, TaskError>(row)
        })
        .await?;
    let Some(row) = row.filter(|row| row.sponsor_opened_at.is_none()) else {
        return Ok(());
    };
    let space = stored_id(&read.space.id).ok_or(TaskError::NotFound)?;
    match state
        .run_retrying_write(async move |write| {
            record_task_opening(write, caller, (space, row.id)).await
        })
        .await
    {
        Err(TaskError::Access(TaskAccessError::Space(error))) if ends_quietly(&error) => Ok(()),
        result => result,
    }
}

// A side write never fails the read it follows, and by then its space may be shut or gone.
pub(super) fn ends_quietly(error: &SpaceAccessError) -> bool {
    matches!(
        error,
        SpaceAccessError::Archived { .. }
            | SpaceAccessError::Held { .. }
            | SpaceAccessError::NotFound
            | SpaceAccessError::Tenant(TenantError::NotFound)
    )
}

// An agent never opens; a person's web read counts only when the page says it is on screen.
fn counts_as_opening(caller: &Caller, opening: Option<Uuid>) -> bool {
    !caller.is_agent()
        && match caller.channel {
            Some(ActorChannel::Cli) => true,
            Some(ActorChannel::Web) => opening.is_some(),
            Some(ActorChannel::Mcp | ActorChannel::WebApi) | None => caller.token.is_some(),
        }
}

fn awaits_opening(caller: &Caller, request: &PersonRequestListItem) -> bool {
    request.status == PersonRequestStatus::Pending
        && request
            .waits_on
            .as_ref()
            .is_some_and(|person| person.id == caller.person_id())
        && request.opened_by != stored_id(caller.person_id())
}

async fn record_request_opening(
    write: &mut Write<'_>,
    caller: &Caller,
    request: &str,
    opening: Option<Uuid>,
) -> Result<(), PersonRequestError> {
    write.begin_side_write(caller, WriteOperation::MarkRequestOpened)?;
    let discovered = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .read_in_tenant(&caller.tenant_id, request)
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    let (row, role) =
        lock_for_reader(write, caller, (&discovered, request), ReaderWrite::Opening).await?;
    let entry = role.map_or(SpaceEntry::Other, SpaceEntry::Target);
    // No caller, as for a pickup: the waiter need not see a space the request is attached to.
    open_request_spaces(write, &row, entry, None).await?;
    let person = require_stored_id(caller.person_id())?;
    if row.status != "pending" || row.waits_on != Some(person) || row.opened_by == Some(person) {
        write.finish_without_record();
        return Ok(());
    }
    let (refs, mut metadata) = event_parts(&row, "pending");
    metadata.remove("before");
    metadata.remove("after");
    let mut opened = row.into_active_model();
    opened.opened_by = Set(Some(person));
    opened.opened_at = Set(Some(stored_time(write.now_millis()?)?));
    opened.opening_id = Set(opening);
    PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .update(opened)
        .await?;
    write.record_metadata(
        WriteOperation::MarkRequestOpened,
        &caller.tenant_id,
        refs,
        metadata,
    );
    Ok(())
}

async fn record_task_opening(
    write: &mut Write<'_>,
    caller: &Caller,
    (space, task): (Uuid, Uuid),
) -> Result<(), TaskError> {
    write.begin_side_write(caller, WriteOperation::MarkRequestOpened)?;
    open_spaces_for(write, &[space], SpaceEntry::Other, None).await?;
    let tenant = require_stored_id(&caller.tenant_id)?;
    let person = require_stored_id(caller.person_id())?;
    let now = stored_time(write.now_millis()?)?;
    TaskRepository::builder()
        .connection(write.transaction())
        .build()
        .mark_sponsor_opened((tenant, task), person, now)
        .await?;
    write.finish_without_record();
    Ok(())
}
