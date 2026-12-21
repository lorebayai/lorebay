use std::collections::{HashMap, HashSet};

use sea_orm::ConnectionTrait;
use serde::Serialize;
use utoipa::ToSchema;
use uuid::Uuid;

use super::key::{KeyKind, format_key};
use super::{PersonRequestError, PersonRequestPerson};
use crate::WriteOperation;
use crate::entity::{
    space_knowledge as entry, space_person, space_person_request as request,
    space_request_relay as relay,
};
use crate::operation::object_refs;
use crate::repository::{
    KnowledgeProposalRepository, MemberRepository, PersonRepository, PersonRequestRepository,
    RequestRelayRepository, TenantRepository,
};
use crate::repository::{KnowledgeRepository, RESULT_BATCH, SpaceRepository};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum DecisionTarget {
    Request { request_id: Uuid, decision_id: Uuid },
}

#[derive(Clone, Debug)]
pub enum NotMeRead {
    Hidden,
    NotFound,
    State(NotMe),
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct NotMe {
    pub state: String,
    pub operation: String,
    pub request: NotMeRequest,
    pub decision: String,
    pub mode: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub voided_by: Option<PersonRequestPerson>,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub struct NotMeRequest {
    pub id: String,
    pub key: String,
}

struct NotMeReadContext {
    reader: space_person::Model,
    requests: HashMap<Uuid, request::Model>,
    relays: HashMap<(Uuid, Uuid), relay::Model>,
    decisions: HashSet<(Uuid, Uuid)>,
}

/// Reads exact decisions under the reader's current request access, without substituting a later decision.
pub async fn read_not_me_states(
    c: &impl ConnectionTrait,
    tenant_id: Uuid,
    reader: Uuid,
    targets: &[DecisionTarget],
) -> Result<HashMap<DecisionTarget, NotMeRead>, PersonRequestError> {
    let mut out: HashMap<_, _> = targets
        .iter()
        .map(|target| (*target, NotMeRead::NotFound))
        .collect();
    if targets.is_empty() {
        return Ok(out);
    }
    let Some(context) = not_me_read_context(c, tenant_id, reader, targets).await? else {
        return Ok(out);
    };
    for target in targets {
        out.insert(*target, context.read(*target)?);
    }
    Ok(out)
}

async fn not_me_read_context(
    c: &impl ConnectionTrait,
    tenant: Uuid,
    reader: Uuid,
    targets: &[DecisionTarget],
) -> Result<Option<NotMeReadContext>, PersonRequestError> {
    if TenantRepository::builder()
        .connection(c)
        .build()
        .by_id(&tenant.to_string())
        .await?
        .is_none()
    {
        return Ok(None);
    }
    let Some(reader) = PersonRepository::builder()
        .connection(c)
        .build()
        .by_ids(&tenant.to_string(), &[reader.to_string()])
        .await?
        .into_iter()
        .find(|person| person.removed_at.is_none() && !person.left)
    else {
        return Ok(None);
    };
    let pairs: Vec<_> = targets
        .iter()
        .map(|target| match *target {
            DecisionTarget::Request {
                request_id,
                decision_id,
            } => (request_id, decision_id),
        })
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let ids: Vec<_> = pairs
        .iter()
        .map(|(id, _)| *id)
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let (requests, decisions) = not_me_requests(c, tenant, reader.id, &ids).await?;
    let relays = RequestRelayRepository::builder()
        .connection(c)
        .build()
        .for_reader(reader.id, &pairs)
        .await?
        .into_iter()
        .map(|relay| ((relay.request_id, relay.id), relay))
        .collect();
    Ok(Some(NotMeReadContext {
        reader,
        requests,
        relays,
        decisions,
    }))
}

type ExactRequestDecisions = (HashMap<Uuid, request::Model>, HashSet<(Uuid, Uuid)>);

async fn not_me_requests(
    c: &impl ConnectionTrait,
    tenant: Uuid,
    reader: Uuid,
    ids: &[Uuid],
) -> Result<ExactRequestDecisions, PersonRequestError> {
    let mut requests = Vec::new();
    let mut decisions = HashSet::new();
    for chunk in ids.chunks(RESULT_BATCH) {
        requests.extend(
            PersonRequestRepository::builder()
                .connection(c)
                .build()
                .by_ids(chunk)
                .await?,
        );
        decisions.extend(
            KnowledgeProposalRepository::builder()
                .connection(c)
                .build()
                .children(chunk)
                .await?
                .into_iter()
                .filter_map(|(child, _)| child.decision_id.map(|id| (child.request_id, id))),
        );
    }
    let spaces: Vec<_> = requests
        .iter()
        .filter(|row| row.tenant_id == tenant)
        .filter_map(|row| row.space_id)
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let allowed = not_me_read_spaces(c, tenant, reader, &spaces).await?;
    let requests = requests
        .into_iter()
        .filter(|row| {
            row.tenant_id == tenant && row.space_id.is_some_and(|id| allowed.contains(&id))
        })
        .map(|row| (row.id, row))
        .collect();
    Ok((requests, decisions))
}

async fn not_me_read_spaces(
    c: &impl ConnectionTrait,
    tenant: Uuid,
    reader: Uuid,
    spaces: &[Uuid],
) -> Result<HashSet<Uuid>, PersonRequestError> {
    let mut allowed = HashSet::new();
    for chunk in spaces.chunks(RESULT_BATCH) {
        allowed.extend(
            MemberRepository::builder()
                .connection(c)
                .build()
                .active_sponsors_in_spaces(chunk, &[reader])
                .await?
                .into_iter()
                .filter(|member| member.tenant_id == tenant)
                .map(|member| member.space_id),
        );
    }
    Ok(allowed)
}

impl NotMeReadContext {
    fn read(&self, target: DecisionTarget) -> Result<NotMeRead, PersonRequestError> {
        let DecisionTarget::Request {
            request_id,
            decision_id,
        } = target;
        let Some(request) = self.requests.get(&request_id) else {
            return Ok(NotMeRead::NotFound);
        };
        let Some(relay) = self.relays.get(&(request_id, decision_id)) else {
            return Ok(
                if request.decision_id == Some(decision_id)
                    || self.decisions.contains(&(request_id, decision_id))
                {
                    NotMeRead::Hidden
                } else {
                    NotMeRead::NotFound
                },
            );
        };
        if relay.person_id != self.reader.id
            || (relay.voided_at.is_none()
                && !matches!(request.status.as_str(), "pending" | "resolved"))
        {
            return Ok(NotMeRead::Hidden);
        }
        Ok(NotMeRead::State(NotMe {
            state: if relay.voided_at.is_some() {
                "voided"
            } else {
                "available"
            }
            .into(),
            operation: "not_me_request".into(),
            request: NotMeRequest {
                id: request_id.to_string(),
                key: format_key(
                    KeyKind::Request,
                    request
                        .number
                        .ok_or_else(|| anyhow::anyhow!("Knowledge request has no number"))?,
                ),
            },
            decision: decision_id.to_string(),
            mode: "hold".into(),
            voided_by: relay.voided_by.map(|id| PersonRequestPerson {
                id: id.to_string(),
                name: self.reader.name.clone(),
            }),
        }))
    }
}

#[derive(Clone, Debug, serde::Deserialize, Serialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct NotMeRequestInput {
    pub decision: String,
    #[serde(default)]
    pub quote: Option<String>,
}

pub async fn not_me_request(
    write: &mut crate::Write<'_>,
    caller: &crate::Caller,
    target: super::PersonRequestTarget<'_>,
    input: NotMeRequestInput,
) -> Result<super::DecidedRequest, PersonRequestError> {
    use super::PersonRequestTarget;
    use crate::{CallTarget, TargetKind, WriteOperation};
    let call = match target {
        PersonRequestTarget::Id(id) => CallTarget::Object(TargetKind::Request, id),
        PersonRequestTarget::Space { space, .. } => CallTarget::Space(space),
    };
    write
        .begin_operation(caller, WriteOperation::NotMeRequest, call)
        .await??;
    let decision = Uuid::parse_str(&input.decision)
        .map_err(|_| super::request_ask::invalid("decision", "Provide a decision UUID."))?;
    let observed = not_me_parent(write, caller, target).await?;
    let relay = relay_for_void(write, caller, &observed, decision).await?;
    let (locked, relay) = lock_not_me_target(write, caller, &observed, &relay).await?;
    check_reopened_waiter(write, caller, &locked).await?;
    let context = super::request_relays::relay_context(
        write,
        caller,
        &locked.parent,
        &locked.entry,
        (input.quote, true),
    )
    .await?;
    let removed = context.map_or_else(Vec::new, |context| context.removed);
    finish_not_me(write, caller, locked, relay, removed).await
}

async fn finish_not_me(
    write: &mut crate::Write<'_>,
    caller: &crate::Caller,
    locked: super::person_request_apply::LockedProposalChild,
    relay: relay::Model,
    removed: Vec<String>,
) -> Result<super::DecidedRequest, PersonRequestError> {
    let decision = relay.id;
    let before = locked.parent.clone();
    let now = write.now_millis()?;
    let parent = reopen_decline(write, locked, relay.person_id, now).await?;
    RequestRelayRepository::builder()
        .connection(write.transaction())
        .build()
        .void(
            relay,
            super::stored::require_stored_id(caller.person_id())?,
            now,
        )
        .await?;
    let mut metadata = super::person_request_events::request_event_metadata(
        &before,
        crate::REQUEST_DECISION_VOIDED,
        false,
    );
    metadata.insert("waits_on_after".into(), serde_json::json!(parent.waits_on));
    metadata.insert("decision".into(), serde_json::json!(decision));
    write.record_kind_metadata(
        WriteOperation::NotMeRequest,
        crate::REQUEST_DECISION_VOIDED,
        &caller.tenant_id,
        (
            vec![object_refs("request", parent.id, parent.space_id)],
            metadata,
        ),
    );
    let request = super::person_requests::person_request_result(
        &caller.tenant_id,
        Some(caller),
        (write.handle(), write.state()),
        parent.space_id.map(|id| id.to_string()).as_deref(),
        super::key::ItemRef::Id(&parent.id.to_string()),
    )
    .await?;
    Ok(super::DecidedRequest { request, removed })
}

async fn relay_for_void(
    write: &crate::Write<'_>,
    caller: &crate::Caller,
    observed: &request::Model,
    decision: Uuid,
) -> Result<relay::Model, PersonRequestError> {
    let relay = RequestRelayRepository::builder()
        .connection(write.transaction())
        .build()
        .peek(observed.id, decision)
        .await?;
    let Some(relay) =
        relay.filter(|relay| Some(relay.person_id) == super::stored::stored_id(caller.person_id()))
    else {
        let own = KnowledgeProposalRepository::builder()
            .connection(write.transaction())
            .build()
            .children(&[observed.id])
            .await?
            .iter()
            .any(|(child, _)| {
                child.decision_id == Some(decision)
                    && child.decided_by == super::stored::stored_id(caller.person_id())
            });
        return Err(if own {
            super::request_ask::invalid(
                "decision",
                "That decline was yours; Not me takes back only a decision recorded in your name.",
            )
        } else {
            PersonRequestError::NotFound
        });
    };
    Ok(relay)
}

async fn not_me_parent(
    write: &crate::Write<'_>,
    caller: &crate::Caller,
    target: super::PersonRequestTarget<'_>,
) -> Result<request::Model, PersonRequestError> {
    use super::space_access::{READ_ROLES, SpaceRole, check_space_membership};
    let repository = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build();
    let (space, item) = match target {
        super::PersonRequestTarget::Id(id) => (
            repository
                .space_of(&caller.tenant_id, id)
                .await?
                .ok_or(PersonRequestError::NotFound)?
                .to_string(),
            super::key::ItemRef::Id(id),
        ),
        super::PersonRequestTarget::Space { space, request } => (
            space.to_owned(),
            super::key::ItemRef::parse(KeyKind::Request, request),
        ),
    };
    let space = check_space_membership(write.access(), caller, &space, READ_ROLES, false).await?;
    if space.role == SpaceRole::Viewer {
        return Err(super::SpaceAccessError::PermissionRequired.into());
    }
    crate::open_space(write, space.space.id, crate::SpaceEntry::Target(space.role)).await?;
    repository
        .read(&space.space.id.to_string(), item)
        .await?
        .ok_or(PersonRequestError::NotFound)
}

async fn lock_not_me_target(
    write: &crate::Write<'_>,
    caller: &crate::Caller,
    parent: &request::Model,
    relay: &relay::Model,
) -> Result<
    (
        super::person_request_apply::LockedProposalChild,
        relay::Model,
    ),
    PersonRequestError,
> {
    let (locked, _) = super::person_request_apply::lock_proposal_rows(
        write,
        caller,
        &relay.space_id.to_string(),
        super::key::ItemRef::Id(&parent.id.to_string()),
        (
            &relay.proposal_id.to_string(),
            crate::WriteOperation::NotMeRequest,
            None,
        ),
    )
    .await?;
    let relay = RequestRelayRepository::builder()
        .connection(write.transaction())
        .build()
        .locked(parent.id, relay.id)
        .await?
        .filter(|row| {
            row.person_id == relay.person_id
                && Some(row.person_id) == super::stored::stored_id(caller.person_id())
                && row.voided_at.is_none()
        })
        .ok_or(PersonRequestError::NotFound)?;
    if locked.proposal.status != "rejected"
        || locked.proposal.decision_id != Some(relay.id)
        || !matches!(locked.parent.status.as_str(), "pending" | "resolved")
    {
        return Err(PersonRequestError::NotFound);
    }
    Ok((locked, relay))
}

async fn check_reopened_waiter(
    write: &crate::Write<'_>,
    caller: &crate::Caller,
    locked: &super::person_request_apply::LockedProposalChild,
) -> Result<(), PersonRequestError> {
    let role = crate::read_role(
        write.transaction(),
        caller.person_id(),
        &locked.proposal.space_id.to_string(),
    )
    .await?;
    match role {
        Some(super::SpaceRole::Admin | super::SpaceRole::Owner) => return Ok(()),
        Some(super::SpaceRole::Contributor)
            if Some(locked.parent.requested_by) != super::stored::stored_id(caller.person_id()) => {
        }
        _ => return Err(super::SpaceAccessError::PermissionRequired.into()),
    }
    let children = KnowledgeProposalRepository::builder()
        .connection(write.transaction())
        .build()
        .children(&[locked.parent.id])
        .await?;
    if children.iter().any(|(child, entry)| {
        (child.id == locked.proposal.id || child.status == "pending")
            && entry
                .as_ref()
                .is_some_and(|entry| super::knowledge_rules::is_rule_change(entry, child))
    }) {
        return Err(super::SpaceAccessError::PermissionRequired.into());
    }
    Ok(())
}

async fn reopen_decline(
    write: &crate::Write<'_>,
    locked: super::person_request_apply::LockedProposalChild,
    person: Uuid,
    now: i64,
) -> Result<request::Model, PersonRequestError> {
    use sea_orm::{IntoActiveModel, Set};
    let mut proposal = locked.proposal.clone().into_active_model();
    proposal.status = Set("pending".into());
    proposal.decision_id = Set(None);
    proposal.decided_by = Set(None);
    proposal.decided_at = Set(None);
    proposal.decline_reason = Set(None);
    proposal.decline_duplicate_of = Set(None);
    proposal.reject_reason = Set(None);
    KnowledgeProposalRepository::builder()
        .connection(write.transaction())
        .build()
        .update(proposal)
        .await?;
    if locked.proposal.action == "create" {
        restore_create(write, locked.entry, now).await?;
    }
    let requests = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build();
    let mut parent = locked.parent.clone().into_active_model();
    if locked.parent.status == "resolved" {
        parent.status = Set("pending".into());
        parent.decided_by = Set(None);
        parent.decided_at = Set(None);
        parent.decided_channel = Set(None);
        parent.decided_device = Set(None);
        parent.decision_id = Set(None);
        parent.waits_on = Set(Some(person));
        if let Some(task) = locked.parent.from_task_id {
            parent.open_task_id = Set(requests.open_task(task).await?.is_none().then_some(task));
        }
    } else if locked.parent.waits_on.is_none() {
        parent.waits_on = Set(Some(person));
    }
    Ok(requests.update(parent).await?)
}

async fn restore_create(
    write: &crate::Write<'_>,
    entry: entry::Model,
    now: i64,
) -> Result<(), PersonRequestError> {
    use sea_orm::{IntoActiveModel, Set};
    let space = entry.space_id.to_string();
    SpaceRepository::builder()
        .connection(write.transaction())
        .build()
        .lock_by_id(&space)
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    let repository = KnowledgeRepository::builder()
        .connection(write.transaction())
        .build();
    let path_key = entry.path.to_lowercase();
    let free = repository
        .path_conflicts(&space, &path_key)
        .await?
        .iter()
        .all(|other| other.id == entry.id);
    let mut model = entry.into_active_model();
    model.deleted_at = Set(None);
    model.path_key = Set(free.then_some(path_key));
    model.updated_at = Set(super::stored::stored_time(now)?);
    repository.update(model).await?;
    Ok(())
}
