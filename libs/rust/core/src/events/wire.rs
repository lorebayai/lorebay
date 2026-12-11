use std::collections::BTreeMap;

use anyhow::{Context, Result};
use chrono::Utc;
use sea_orm::{ColumnTrait, DatabaseTransaction, EntityTrait, QueryFilter, QuerySelect};
use serde_json::Value;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::{Actor, ActorChannel, ActorKind, Event, OWNER_AUTHORIZED, keep_moment_facts};
use crate::domain::role_in_space;
use crate::domain::stored::require_stored_id;
use crate::entity::{space, space_person, space_tenant};
use crate::{
    Caller, LibraryState, OperationWriteRecord, SpaceRole, WriteOperation, WriteScope, read_role,
};

/// `RefuseAgentFile`: a store that ended with nothing committed.
pub const FILE_STORE_ENDED: EventKind = EventKind {
    name: "file.store_ended",
    version: 1,
};
/// `CompleteAgentFile`: a file committed.
pub const FILE_UPLOADED: EventKind = EventKind {
    name: "file.uploaded",
    version: 1,
};
/// `DeleteAgentFile`, with [`OWNER_AUTHORIZED`] in its metadata.
pub const FILE_VERSION_DELETED: EventKind = EventKind {
    name: "file.version_deleted",
    version: 1,
};
/// `ChangeKnowledgeEntry`.
pub const KNOWLEDGE_EDITED: EventKind = EventKind {
    name: "knowledge.edited",
    version: 1,
};
/// `DeleteKnowledgeEntry`.
pub const KNOWLEDGE_REMOVED: EventKind = EventKind {
    name: "knowledge.removed",
    version: 1,
};
/// `RollBackKnowledgeEntry`: an earlier version restored, a removed entry included.
pub const KNOWLEDGE_RESTORED: EventKind = EventKind {
    name: "knowledge.restored",
    version: 1,
};
/// `CreateKnowledgeEntry`.
pub const KNOWLEDGE_WRITTEN: EventKind = EventKind {
    name: "knowledge.written",
    version: 1,
};
/// `AddMember`: a moment for the person added.
pub const MEMBER_ADDED: EventKind = EventKind {
    name: "member.added",
    version: 1,
};
/// `ChangeMember`: a moment for a person made an Owner or a Viewer.
pub const MEMBER_CHANGED: EventKind = EventKind {
    name: "member.changed",
    version: 1,
};
/// `RemoveMember`: a moment for the person removed.
pub const MEMBER_REMOVED: EventKind = EventKind {
    name: "member.removed",
    version: 1,
};
/// `AddPerson`: a moment for the person.
pub const PERSON_ADDED: EventKind = EventKind {
    name: "person.added",
    version: 1,
};
/// `ChangePerson`.
pub const PERSON_CHANGED: EventKind = EventKind {
    name: "person.changed",
    version: 1,
};
/// `RemovePerson`, with `metadata.left` true for a leaving: a moment for the person.
pub const PERSON_REMOVED: EventKind = EventKind {
    name: "person.removed",
    version: 1,
};
/// `ChangePersonGrants`: the operation's stored before and after grants.
pub const PERSON_GRANTS_CHANGED: EventKind = EventKind {
    name: "person.grants_changed",
    version: 1,
};
/// Automatic membership or person departure passes an open request on, with its actual before and after assignees.
pub const REQUEST_PASSED_ON: EventKind = EventKind {
    name: "request.passed_on",
    version: 1,
};
/// `SubmitPersonRequest`: children appended to an already open parent.
pub const REQUEST_PROPOSALS_ADDED: EventKind = EventKind {
    name: "request.proposals_added",
    version: 1,
};
/// A child decision while other proposals keep the parent open.
pub const REQUEST_PROPOSAL_DECIDED: EventKind = EventKind {
    name: "request.proposal_decided",
    version: 1,
};
/// `SubmitPersonRequest`.
pub const REQUEST_CREATED: EventKind = EventKind {
    name: "request.created",
    version: 1,
};
/// `ApprovePersonRequest` and `RejectPersonRequest`.
pub const REQUEST_RESOLVED: EventKind = EventKind {
    name: "request.resolved",
    version: 1,
};
/// `RevisePersonRequest`.
pub const REQUEST_REVISED: EventKind = EventKind {
    name: "request.revised",
    version: 1,
};
/// `ChangeSpace`.
pub const SPACE_CHANGED: EventKind = EventKind {
    name: "space.changed",
    version: 1,
};
/// `CreateSpace`.
pub const SPACE_CREATED: EventKind = EventKind {
    name: "space.created",
    version: 1,
};
/// `ChangeTask`.
pub const TASK_CHANGED: EventKind = EventKind {
    name: "task.changed",
    version: 1,
};
/// `AddCheckpoint`.
pub const TASK_CHECKPOINT_ADDED: EventKind = EventKind {
    name: "task.checkpoint_added",
    version: 1,
};
/// `ClaimTask`.
pub const TASK_CLAIMED: EventKind = EventKind {
    name: "task.claimed",
    version: 1,
};
/// `CreateTask`: a planned task.
pub const TASK_PLANNED: EventKind = EventKind {
    name: "task.planned",
    version: 1,
};
/// `StartTask`.
pub const TASK_STARTED: EventKind = EventKind {
    name: "task.started",
    version: 1,
};
/// `ChangeTenant`.
pub const TENANT_CHANGED: EventKind = EventKind {
    name: "tenant.changed",
    version: 1,
};
/// `CreateTenant`.
pub const TENANT_CREATED: EventKind = EventKind {
    name: "tenant.created",
    version: 1,
};
/// `DeleteTenant`: a moment for each of its people.
pub const TENANT_DELETED: EventKind = EventKind {
    name: "tenant.deleted",
    version: 1,
};

/// A kind and its schema version, defined beside the write operations that record it.
#[derive(Clone, Copy, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct EventKind {
    /// `<object>.<what happened>`.
    pub name: &'static str,
    /// At least 1. It rises when a field's meaning changes or a field goes.
    pub version: i16,
}

/// Every kind Core records, with its schema versions, for consumers that name the kinds they take.
pub fn event_kinds() -> BTreeMap<String, Vec<i16>> {
    CORE_KINDS
        .iter()
        .map(|kind| (kind.name.to_owned(), vec![kind.version]))
        .collect()
}

const CORE_KINDS: &[EventKind] = &[
    FILE_STORE_ENDED,
    FILE_UPLOADED,
    FILE_VERSION_DELETED,
    KNOWLEDGE_EDITED,
    KNOWLEDGE_REMOVED,
    KNOWLEDGE_RESTORED,
    KNOWLEDGE_WRITTEN,
    MEMBER_ADDED,
    MEMBER_CHANGED,
    MEMBER_REMOVED,
    PERSON_ADDED,
    PERSON_CHANGED,
    PERSON_GRANTS_CHANGED,
    PERSON_REMOVED,
    REQUEST_CREATED,
    REQUEST_PASSED_ON,
    REQUEST_PROPOSALS_ADDED,
    REQUEST_PROPOSAL_DECIDED,
    REQUEST_RESOLVED,
    REQUEST_REVISED,
    SPACE_CHANGED,
    SPACE_CREATED,
    TASK_CHANGED,
    TASK_CHECKPOINT_ADDED,
    TASK_CLAIMED,
    TASK_PLANNED,
    TASK_STARTED,
    TENANT_CHANGED,
    TENANT_CREATED,
    TENANT_DELETED,
];
const LEFT: &str = "left";
const PERSON: &str = "person";

/// The operation's name on its events and the kind it records; `None` where no contract names a kind.
const fn wire(operation: WriteOperation) -> (&'static str, Option<EventKind>) {
    match operation {
        WriteOperation::AddCheckpoint => ("AddCheckpoint", Some(TASK_CHECKPOINT_ADDED)),
        WriteOperation::AddMember => ("AddMember", Some(MEMBER_ADDED)),
        WriteOperation::AddPerson => ("AddPerson", Some(PERSON_ADDED)),
        WriteOperation::ApprovePersonRequest => ("ApprovePersonRequest", Some(REQUEST_RESOLVED)),
        WriteOperation::ChangeKnowledgeEntry => ("ChangeKnowledgeEntry", Some(KNOWLEDGE_EDITED)),
        WriteOperation::ChangeMember => ("ChangeMember", Some(MEMBER_CHANGED)),
        WriteOperation::ChangePerson => ("ChangePerson", Some(PERSON_CHANGED)),
        WriteOperation::ChangePersonGrants => ("ChangePersonGrants", Some(PERSON_GRANTS_CHANGED)),
        WriteOperation::ChangeProfile => ("ChangeProfile", None),
        WriteOperation::ChangeSpace => ("ChangeSpace", Some(SPACE_CHANGED)),
        WriteOperation::ChangeTask => ("ChangeTask", Some(TASK_CHANGED)),
        WriteOperation::ChangeTenant => ("ChangeTenant", Some(TENANT_CHANGED)),
        WriteOperation::ClaimTask => ("ClaimTask", Some(TASK_CLAIMED)),
        WriteOperation::CompleteAgentFile => ("CompleteAgentFile", Some(FILE_UPLOADED)),
        WriteOperation::CreateAccount => ("CreateAccount", None),
        WriteOperation::CreateCliSignIn => ("CreateCliSignIn", None),
        WriteOperation::CreateKnowledgeEntry => ("CreateKnowledgeEntry", Some(KNOWLEDGE_WRITTEN)),
        WriteOperation::CreateSession => ("CreateSession", None),
        WriteOperation::CreateSetupLink => ("CreateSetupLink", None),
        WriteOperation::CreateSpace => ("CreateSpace", Some(SPACE_CREATED)),
        WriteOperation::CreateTask => ("CreateTask", Some(TASK_PLANNED)),
        WriteOperation::CreateTenant => ("CreateTenant", Some(TENANT_CREATED)),
        WriteOperation::DeleteAccount => ("DeleteAccount", None),
        WriteOperation::DeleteAgentFile => ("DeleteAgentFile", Some(FILE_VERSION_DELETED)),
        WriteOperation::DeleteCheckpoint => ("DeleteCheckpoint", None),
        WriteOperation::DeleteExpiredAuthorizationCodes => {
            ("DeleteExpiredAuthorizationCodes", None)
        }
        WriteOperation::DeleteExpiredDeviceSignInRequests => {
            ("DeleteExpiredDeviceSignInRequests", None)
        }
        WriteOperation::DeleteExpiredSignIns => ("DeleteExpiredSignIns", None),
        WriteOperation::DeleteKnowledgeEntry => ("DeleteKnowledgeEntry", Some(KNOWLEDGE_REMOVED)),
        WriteOperation::DeleteReplacedRefreshTokens => ("DeleteReplacedRefreshTokens", None),
        WriteOperation::DeleteTask => ("DeleteTask", None),
        WriteOperation::DeleteTenant => ("DeleteTenant", Some(TENANT_DELETED)),
        WriteOperation::DeleteUnusedClients => ("DeleteUnusedClients", None),
        WriteOperation::EndAbandonedStores => ("EndAbandonedStores", Some(FILE_STORE_ENDED)),
        WriteOperation::PassPersonRequest => ("PassPersonRequest", Some(REQUEST_PASSED_ON)),
        WriteOperation::RefuseAgentFile => ("RefuseAgentFile", Some(FILE_STORE_ENDED)),
        WriteOperation::RegisterAgentFile => ("RegisterAgentFile", None),
        WriteOperation::RejectPersonRequest => ("RejectPersonRequest", Some(REQUEST_RESOLVED)),
        WriteOperation::ReleaseTask => ("ReleaseTask", None),
        WriteOperation::RemoveMember => ("RemoveMember", Some(MEMBER_REMOVED)),
        WriteOperation::RemovePerson => ("RemovePerson", Some(PERSON_REMOVED)),
        WriteOperation::RevisePersonRequest => ("RevisePersonRequest", Some(REQUEST_REVISED)),
        WriteOperation::RollBackKnowledgeEntry => {
            ("RollBackKnowledgeEntry", Some(KNOWLEDGE_RESTORED))
        }
        WriteOperation::StartTask => ("StartTask", Some(TASK_STARTED)),
        WriteOperation::SubmitPersonRequest => ("SubmitPersonRequest", Some(REQUEST_CREATED)),
    }
}

/// Appends each recorded operation's event in the write's transaction, keeping each moment's facts first.
pub(crate) async fn append_write_events(
    state: &LibraryState,
    transaction: &DatabaseTransaction,
    records: &[OperationWriteRecord],
) -> Result<()> {
    let mut events = Vec::with_capacity(records.len());
    for record in records {
        let (operation, Some(kind)) = wire(record.operation) else {
            continue;
        };
        let kind = if kind == REQUEST_CREATED
            && record.metadata.get("request_opened") == Some(&Value::Bool(false))
        {
            REQUEST_PROPOSALS_ADDED
        } else if kind == REQUEST_RESOLVED
            && record.metadata.get("request_resolved") == Some(&Value::Bool(false))
        {
            REQUEST_PROPOSAL_DECIDED
        } else {
            kind
        };
        let Some(mut event) = write_event(record, operation, kind)? else {
            continue;
        };
        event.metadata.extend(record.metadata.clone());
        complete(transaction, record, kind, &mut event).await?;
        events.push(event);
    }
    state.events().append(transaction, &events).await?;
    Ok(())
}

fn write_event(
    record: &OperationWriteRecord,
    operation: &'static str,
    kind: EventKind,
) -> Result<Option<Event>> {
    let (tenant_id, account_id) = match &record.scope {
        WriteScope::Account(id) => (None, Some(require_stored_id(id)?)),
        WriteScope::Server => return Ok(None),
        WriteScope::Tenant(id) => (Some(require_stored_id(id)?), None),
    };
    let actor = record.caller.as_ref().map(actor).transpose()?;
    Ok(Some(
        Event::builder()
            .id(Uuid::now_v7())
            .kind(kind.name)
            .schema_version(kind.version)
            .operation(operation)
            .occurred_at(Utc::now())
            .tenant_id(tenant_id)
            .account_id(account_id)
            .actor(actor)
            .refs(record.refs.first().cloned().unwrap_or_default())
            .build(),
    ))
}

fn actor(caller: &Caller) -> Result<Actor> {
    let (kind, channel) = if caller.agent_name.is_some() {
        (ActorKind::Agent, ActorChannel::Mcp)
    } else {
        (ActorKind::Person, ActorChannel::WebApi)
    };
    Ok(Actor::builder()
        .kind(kind)
        .person_id(require_stored_id(caller.person_id())?)
        .channel(channel)
        .build())
}

async fn complete(
    transaction: &DatabaseTransaction,
    record: &OperationWriteRecord,
    kind: EventKind,
    event: &mut Event,
) -> Result<()> {
    match kind {
        FILE_VERSION_DELETED => mark_owner_authorized(transaction, record, event).await,
        MEMBER_ADDED | MEMBER_REMOVED => member_moment(transaction, event).await,
        MEMBER_CHANGED => {
            if made_owner_or_viewer(transaction, event).await? {
                member_moment(transaction, event).await?;
            }
            Ok(())
        }
        REQUEST_PASSED_ON => {
            if let Some(person) = event
                .metadata
                .get("after")
                .and_then(|after| after.get("waits_on"))
                .and_then(Value::as_str)
            {
                event.recipients = vec![Uuid::parse_str(person)?];
                keep_names(transaction, event).await?;
            }
            Ok(())
        }
        PERSON_ADDED => {
            person_moment(transaction, event).await?;
            Ok(())
        }
        PERSON_REMOVED => {
            let left = person_moment(transaction, event).await?;
            event.metadata.insert(LEFT.to_owned(), Value::Bool(left));
            Ok(())
        }
        TENANT_DELETED => tenant_moment(transaction, event).await,
        _ => Ok(()),
    }
}

// The audit log keeps a deleted version's entry only when Core authorized the actor as the space's Owner.
async fn mark_owner_authorized(
    transaction: &DatabaseTransaction,
    record: &OperationWriteRecord,
    event: &mut Event,
) -> Result<()> {
    let mut authorized = false;
    if let (Some(caller), Some(space_id)) = (&record.caller, event.refs.space_id) {
        let role = role_in_space(transaction, caller, &space_id.to_string()).await?;
        authorized = role == Some(SpaceRole::Owner);
    }
    event
        .metadata
        .insert(OWNER_AUTHORIZED.to_owned(), Value::Bool(authorized));
    Ok(())
}

// A changed member's row still exists, so its role is read after the change.
async fn made_owner_or_viewer(transaction: &DatabaseTransaction, event: &Event) -> Result<bool> {
    let (Some(space_id), Some(record)) = (event.refs.space_id, &event.refs.record) else {
        return Ok(false);
    };
    if record.kind != PERSON {
        return Ok(false);
    }
    let role = read_role(transaction, &record.id.to_string(), &space_id.to_string()).await?;
    Ok(matches!(role, Some(SpaceRole::Owner | SpaceRole::Viewer)))
}

/// Makes the member's person the moment's recipient and keeps its names; an agent member has none.
async fn member_moment(transaction: &DatabaseTransaction, event: &mut Event) -> Result<()> {
    event.recipients = event
        .refs
        .record
        .iter()
        .filter(|record| record.kind == PERSON)
        .map(|record| record.id)
        .collect();
    keep_names(transaction, event).await
}

/// Makes the person the moment's recipient and keeps its names. Answers whether the person left.
async fn person_moment(transaction: &DatabaseTransaction, event: &mut Event) -> Result<bool> {
    let person_id = event
        .refs
        .record
        .as_ref()
        .map(|record| record.id)
        .context("a person event names its person")?;
    let person = space_person::Entity::find_by_id(person_id)
        .one(transaction)
        .await?
        .context("an added or removed person's row exists")?;
    event.recipients = vec![person_id];
    keep_names(transaction, event).await?;
    Ok(person.left)
}

async fn tenant_moment(transaction: &DatabaseTransaction, event: &mut Event) -> Result<()> {
    let tenant_id = event.tenant_id.context("a tenant event names its tenant")?;
    event.recipients = space_person::Entity::find()
        .select_only()
        .column(space_person::Column::Id)
        .filter(space_person::Column::TenantId.eq(tenant_id))
        .filter(space_person::Column::RemovedAt.is_null())
        .into_tuple()
        .all(transaction)
        .await?;
    keep_names(transaction, event).await
}

/// Keeps the tenant's, space's and actor's names, read whether or not they are deleted, so the moment still renders.
async fn keep_names(transaction: &DatabaseTransaction, event: &Event) -> Result<()> {
    if event.recipients.is_empty() {
        return Ok(());
    }
    let mut names = BTreeMap::new();
    if let Some(tenant_id) = event.tenant_id
        && let Some(tenant) = space_tenant::Entity::find_by_id(tenant_id)
            .one(transaction)
            .await?
    {
        names.insert(tenant_id, tenant.name);
    }
    if let Some(space_id) = event.refs.space_id
        && let Some(space) = space::Entity::find_by_id(space_id).one(transaction).await?
    {
        names.insert(space_id, space.name);
    }
    if let Some(actor) = &event.actor
        && let Some(person) = space_person::Entity::find_by_id(actor.person_id)
            .one(transaction)
            .await?
    {
        names.insert(actor.person_id, person.name);
    }
    keep_moment_facts(transaction, event, &names).await?;
    Ok(())
}
