use std::collections::{BTreeMap, HashSet};

use anyhow::{Context, Result};
use chrono::Utc;
use lorebay_storage::{ErasureCause, Scope, ScopeKind, covering_tombstones};
use sea_orm::{
    ColumnTrait, DatabaseTransaction, EntityTrait, PrimaryKeyTrait, QueryFilter, QuerySelect,
};
use serde_json::Value;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::{
    Actor, ActorChannel, ActorKind, Event, OWNER_AUTHORIZED, TARGET_PUBLIC_ID, keep_moment_facts,
    push_fact_key_scopes, target_scope_kind,
};
use crate::domain::display_name_or_derived;
use crate::domain::id::encode_task_id;
use crate::domain::role_in_space;
use crate::domain::stored::require_stored_id;
use crate::entity::{
    space, space_agent_file, space_knowledge, space_person, space_task, space_tenant,
};
use crate::repository::MemberRepository;
use crate::{
    Caller, LibraryState, OperationWriteRecord, SpaceRole, WriteOperation, WriteScope, read_role,
};

/// A lead's decline of a pending agent join.
pub const AGENT_DECLINED: EventKind = EventKind {
    name: "agent.declined",
    version: 1,
};
/// One required OK for an agent join.
pub const AGENT_OK_GIVEN: EventKind = EventKind {
    name: "agent.ok_given",
    version: 1,
};
/// A stable agent identity renamed.
pub const AGENT_RENAMED: EventKind = EventKind {
    name: "agent.renamed",
    version: 1,
};
/// An agent membership newly active or pending.
pub const MEMBER_JOINED: EventKind = EventKind {
    name: "member.joined",
    version: 1,
};
/// `RemoveAgent`.
pub const AGENT_REMOVED: EventKind = EventKind {
    name: "agent.removed_from_space",
    version: 1,
};
/// `RotateJoinCode`.
pub const SPACE_JOIN_CODE_ROTATED: EventKind = EventKind {
    name: "space.join_code_rotated",
    version: 1,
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
/// `ApprovePersonRequest` while other proposals keep the parent open.
pub const KNOWLEDGE_APPROVED: EventKind = EventKind {
    name: "knowledge.approved",
    version: 1,
};
/// `RejectPersonRequest` while other proposals keep the parent open.
pub const KNOWLEDGE_DECLINED: EventKind = EventKind {
    name: "knowledge.declined",
    version: 1,
};
/// `ChangeKnowledgeEntry`.
pub const KNOWLEDGE_EDITED: EventKind = EventKind {
    name: "knowledge.edited",
    version: 1,
};
/// `SubmitPersonRequest`: proposals appended to an already open parent.
pub const KNOWLEDGE_PROPOSED: EventKind = EventKind {
    name: "knowledge.proposed",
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
/// `WithdrawPersonRequest`.
pub const REQUEST_WITHDRAWN: EventKind = EventKind {
    name: "request.withdrawn",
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
    AGENT_DECLINED,
    AGENT_OK_GIVEN,
    AGENT_RENAMED,
    MEMBER_JOINED,
    AGENT_REMOVED,
    SPACE_JOIN_CODE_ROTATED,
    FILE_STORE_ENDED,
    FILE_UPLOADED,
    FILE_VERSION_DELETED,
    KNOWLEDGE_APPROVED,
    KNOWLEDGE_DECLINED,
    KNOWLEDGE_EDITED,
    KNOWLEDGE_PROPOSED,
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
    REQUEST_RESOLVED,
    REQUEST_REVISED,
    REQUEST_WITHDRAWN,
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
    (operation_name(operation), event_kind(operation))
}

const fn operation_name(operation: WriteOperation) -> &'static str {
    match operation {
        WriteOperation::AddCheckpoint => "AddCheckpoint",
        WriteOperation::AddMember => "AddMember",
        WriteOperation::AddPerson => "AddPerson",
        WriteOperation::ApprovePersonRequest => "ApprovePersonRequest",
        WriteOperation::BindAgentSession => "BindAgentSession",
        WriteOperation::ChangeKnowledgeEntry => "ChangeKnowledgeEntry",
        WriteOperation::ChangeMember => "ChangeMember",
        WriteOperation::ChangePerson => "ChangePerson",
        WriteOperation::ChangePersonGrants => "ChangePersonGrants",
        WriteOperation::ChangeProfile => "ChangeProfile",
        WriteOperation::ChangeSpace => "ChangeSpace",
        WriteOperation::ChangeTask => "ChangeTask",
        WriteOperation::ChangeTenant => "ChangeTenant",
        WriteOperation::ClaimTask => "ClaimTask",
        WriteOperation::CompleteAgentFile => "CompleteAgentFile",
        WriteOperation::CreateAccount => "CreateAccount",
        WriteOperation::CreateAgentSignIn => "CreateAgentSignIn",
        WriteOperation::CreateCliSignIn => "CreateCliSignIn",
        WriteOperation::CreateKnowledgeEntry => "CreateKnowledgeEntry",
        WriteOperation::CreateSession => "CreateSession",
        WriteOperation::CreateSetupLink => "CreateSetupLink",
        WriteOperation::CreateSpace => "CreateSpace",
        WriteOperation::CreateTask => "CreateTask",
        WriteOperation::CreateTenant => "CreateTenant",
        WriteOperation::DeclineAgent => "DeclineAgent",
        WriteOperation::DeleteAccount => "DeleteAccount",
        WriteOperation::DeleteAgentFile => "DeleteAgentFile",
        WriteOperation::DeleteCheckpoint => "DeleteCheckpoint",
        WriteOperation::DeleteExpiredAuthorizationCodes => "DeleteExpiredAuthorizationCodes",
        WriteOperation::DeleteExpiredConsentHandOffs => "DeleteExpiredConsentHandOffs",
        WriteOperation::DeleteExpiredDeviceSignInRequests => "DeleteExpiredDeviceSignInRequests",
        WriteOperation::DeleteExpiredSignIns => "DeleteExpiredSignIns",
        WriteOperation::DeleteKnowledgeEntry => "DeleteKnowledgeEntry",
        WriteOperation::DeleteReplacedRefreshTokens => "DeleteReplacedRefreshTokens",
        WriteOperation::DeleteTask => "DeleteTask",
        WriteOperation::DeleteTenant => "DeleteTenant",
        WriteOperation::DeleteUnusedClients => "DeleteUnusedClients",
        WriteOperation::DisconnectAgent => "DisconnectAgent",
        WriteOperation::DisconnectSignIn => "DisconnectSignIn",
        WriteOperation::EndAbandonedStores => "EndAbandonedStores",
        WriteOperation::JoinSpace => "JoinSpace",
        WriteOperation::MarkUnusedAgentSignIn => "MarkUnusedAgentSignIn",
        WriteOperation::OkAgent => "OkAgent",
        WriteOperation::WithdrawPersonRequest => "WithdrawPersonRequest",
        WriteOperation::PassPersonRequest => "PassPersonRequest",
        WriteOperation::RefuseAgentFile => "RefuseAgentFile",
        WriteOperation::RegisterAgentFile => "RegisterAgentFile",
        WriteOperation::RejectPersonRequest => "RejectPersonRequest",
        WriteOperation::ReleaseTask => "ReleaseTask",
        WriteOperation::RemoveAgent => "RemoveAgent",
        WriteOperation::RemoveMember => "RemoveMember",
        WriteOperation::RemovePerson => "RemovePerson",
        WriteOperation::RevisePersonRequest => "RevisePersonRequest",
        WriteOperation::RollBackKnowledgeEntry => "RollBackKnowledgeEntry",
        WriteOperation::RotateJoinCode => "RotateJoinCode",
        WriteOperation::StartTask => "StartTask",
        WriteOperation::SubmitPersonRequest => "SubmitPersonRequest",
    }
}

const fn event_kind(operation: WriteOperation) -> Option<EventKind> {
    match operation {
        WriteOperation::AddCheckpoint => Some(TASK_CHECKPOINT_ADDED),
        WriteOperation::AddMember => Some(MEMBER_ADDED),
        WriteOperation::AddPerson => Some(PERSON_ADDED),
        WriteOperation::ApprovePersonRequest => Some(REQUEST_RESOLVED),
        WriteOperation::BindAgentSession => None,
        WriteOperation::ChangeKnowledgeEntry => Some(KNOWLEDGE_EDITED),
        WriteOperation::ChangeMember => Some(MEMBER_CHANGED),
        WriteOperation::ChangePerson => Some(PERSON_CHANGED),
        WriteOperation::ChangePersonGrants => Some(PERSON_GRANTS_CHANGED),
        WriteOperation::ChangeProfile => None,
        WriteOperation::ChangeSpace => Some(SPACE_CHANGED),
        WriteOperation::ChangeTask => Some(TASK_CHANGED),
        WriteOperation::ChangeTenant => Some(TENANT_CHANGED),
        WriteOperation::ClaimTask => Some(TASK_CLAIMED),
        WriteOperation::CompleteAgentFile => Some(FILE_UPLOADED),
        WriteOperation::CreateAccount => None,
        WriteOperation::CreateAgentSignIn => None,
        WriteOperation::CreateCliSignIn => None,
        WriteOperation::CreateKnowledgeEntry => Some(KNOWLEDGE_WRITTEN),
        WriteOperation::CreateSession => None,
        WriteOperation::CreateSetupLink => None,
        WriteOperation::CreateSpace => Some(SPACE_CREATED),
        WriteOperation::CreateTask => Some(TASK_PLANNED),
        WriteOperation::CreateTenant => Some(TENANT_CREATED),
        WriteOperation::DeclineAgent => Some(AGENT_DECLINED),
        WriteOperation::DeleteAccount => None,
        WriteOperation::DeleteAgentFile => Some(FILE_VERSION_DELETED),
        WriteOperation::DeleteCheckpoint => None,
        WriteOperation::DeleteExpiredAuthorizationCodes => None,
        WriteOperation::DeleteExpiredConsentHandOffs => None,
        WriteOperation::DeleteExpiredDeviceSignInRequests => None,
        WriteOperation::DeleteExpiredSignIns => None,
        WriteOperation::DeleteKnowledgeEntry => Some(KNOWLEDGE_REMOVED),
        WriteOperation::DeleteReplacedRefreshTokens => None,
        WriteOperation::DeleteTask => None,
        WriteOperation::DeleteTenant => Some(TENANT_DELETED),
        WriteOperation::DeleteUnusedClients => None,
        WriteOperation::DisconnectAgent => None,
        WriteOperation::DisconnectSignIn => None,
        WriteOperation::EndAbandonedStores => Some(FILE_STORE_ENDED),
        WriteOperation::JoinSpace => None,
        WriteOperation::MarkUnusedAgentSignIn => None,
        WriteOperation::OkAgent => Some(AGENT_OK_GIVEN),
        WriteOperation::WithdrawPersonRequest => Some(REQUEST_WITHDRAWN),
        WriteOperation::PassPersonRequest => Some(REQUEST_PASSED_ON),
        WriteOperation::RefuseAgentFile => Some(FILE_STORE_ENDED),
        WriteOperation::RegisterAgentFile => None,
        WriteOperation::RejectPersonRequest => Some(REQUEST_RESOLVED),
        WriteOperation::ReleaseTask => None,
        WriteOperation::RemoveAgent => Some(AGENT_REMOVED),
        WriteOperation::RemoveMember => Some(MEMBER_REMOVED),
        WriteOperation::RemovePerson => Some(PERSON_REMOVED),
        WriteOperation::RevisePersonRequest => Some(REQUEST_REVISED),
        WriteOperation::RollBackKnowledgeEntry => Some(KNOWLEDGE_RESTORED),
        WriteOperation::RotateJoinCode => Some(SPACE_JOIN_CODE_ROTATED),
        WriteOperation::StartTask => Some(TASK_STARTED),
        WriteOperation::SubmitPersonRequest => Some(REQUEST_CREATED),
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
        let (operation, default_kind) = wire(record.operation);
        let Some(kind) = record.event_kind.or(default_kind) else {
            continue;
        };
        let Some(mut event) = write_event(record, operation, kind)? else {
            continue;
        };
        event.metadata.extend(record.metadata.clone());
        complete(transaction, record, kind, &mut event).await?;
        if event.tenant_id.is_some() {
            keep_names(transaction, &event, &record.fact_names).await?;
        }
        events.push(event.clone());
        if let Some(kind) = membership_transition(record) {
            event.id = Uuid::now_v7();
            event.kind = kind.name.into();
            event.schema_version = kind.version;
            event.recipients.clear();
            event.metadata = serde_json::from_value(serde_json::json!({
                "before":{"state":"pending"}, "after":{"state":record.metadata["member_state"]}
            }))?;
            keep_names(transaction, &event, &record.fact_names).await?;
            events.push(event);
        }
    }
    state.events().append(transaction, &events).await?;
    Ok(())
}

fn membership_transition(record: &OperationWriteRecord) -> Option<EventKind> {
    if record.metadata.get("membership_changed") != Some(&Value::Bool(true)) {
        return None;
    }
    match record.operation {
        WriteOperation::OkAgent => Some(MEMBER_CHANGED),
        WriteOperation::DeclineAgent => Some(MEMBER_REMOVED),
        _ => None,
    }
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
    let (kind, default_channel) = if caller.is_agent() {
        (ActorKind::Agent, ActorChannel::Mcp)
    } else {
        (ActorKind::Person, ActorChannel::WebApi)
    };
    let channel = caller.channel.unwrap_or(default_channel);
    Ok(Actor::builder()
        .kind(kind)
        .person_id(require_stored_id(caller.person_id())?)
        .channel(channel)
        .agent_id(caller.agent_id())
        .sign_in_id(
            caller
                .agent_sign_in_id
                .as_deref()
                .map(require_stored_id)
                .transpose()?,
        )
        .build())
}

async fn complete(
    transaction: &DatabaseTransaction,
    record: &OperationWriteRecord,
    kind: EventKind,
    event: &mut Event,
) -> Result<()> {
    record_task_public_id(transaction, event).await?;
    match kind {
        FILE_VERSION_DELETED => mark_owner_authorized(transaction, record, event).await,
        AGENT_DECLINED | AGENT_REMOVED => {
            if let (Some(space), Some(agent)) = (event.refs.space_id, agent_subject(event))
                && let Some(member) = MemberRepository::builder()
                    .connection(transaction)
                    .build()
                    .by_agent(space, agent)
                    .await?
                && (kind == AGENT_DECLINED
                    || event.actor.as_ref().map(|actor| actor.person_id) != Some(member.account_id))
            {
                event.recipients = vec![member.account_id];
            }
            Ok(())
        }
        MEMBER_ADDED | MEMBER_REMOVED => {
            member_moment(event);
            Ok(())
        }
        MEMBER_CHANGED => {
            if made_owner_or_viewer(transaction, event).await? {
                member_moment(event);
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

// Carries the task's Base32 public ID on the event so it survives physical task deletion.
async fn record_task_public_id(transaction: &DatabaseTransaction, event: &mut Event) -> Result<()> {
    let Some(record) = event
        .refs
        .record
        .as_ref()
        .filter(|record| record.kind == "task")
    else {
        return Ok(());
    };
    if let Some(random_id) = space_task::Entity::find_by_id(record.id)
        .select_only()
        .column(space_task::Column::RandomId)
        .into_tuple::<Uuid>()
        .one(transaction)
        .await?
    {
        event.metadata.insert(
            TARGET_PUBLIC_ID.to_owned(),
            Value::String(encode_task_id(random_id)),
        );
    }
    Ok(())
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

/// Makes a person member the moment's recipient; an agent member has none.
fn member_moment(event: &mut Event) {
    event.recipients = event
        .refs
        .record
        .iter()
        .filter(|record| record.kind == PERSON)
        .map(|record| record.id)
        .collect();
}

/// Makes the person the moment's recipient. Answers whether the person left.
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
    Ok(())
}

/// Keeps the tenant's, space's, actor's, and non-erased target names so the moment still renders.
async fn keep_names(
    transaction: &DatabaseTransaction,
    event: &Event,
    fact_names: &BTreeMap<Uuid, String>,
) -> Result<()> {
    let erased = erased_scopes_for_event(transaction, event, fact_names).await?;
    if event.tenant_id.is_some_and(|id| erased.contains(&id))
        || event.account_id.is_some_and(|id| erased.contains(&id))
    {
        return Ok(());
    }
    let mut names = BTreeMap::new();
    keep_scope_names(transaction, event, &erased, &mut names).await?;
    let space_erased = event.refs.space_id.is_some_and(|id| erased.contains(&id));
    let outermost_erased = event
        .refs
        .outermost
        .as_ref()
        .is_some_and(|outermost| erased.contains(&outermost.id));
    if !space_erased {
        if let Some(outermost) = &event.refs.outermost
            && !erased.contains(&outermost.id)
        {
            keep_reference_name(transaction, outermost, &mut names).await?;
        }
        if let Some(record) = &event.refs.record
            && !erased.contains(&record.id)
            && !outermost_erased
        {
            keep_reference_name(transaction, record, &mut names).await?;
        }
        if !outermost_erased {
            for (id, name) in fact_names {
                if !erased.contains(id) {
                    names.entry(*id).or_insert_with(|| name.clone());
                }
            }
        }
    }
    keep_moment_facts(transaction, event, &names).await?;
    Ok(())
}

async fn keep_scope_names(
    transaction: &DatabaseTransaction,
    event: &Event,
    erased: &HashSet<Uuid>,
    names: &mut BTreeMap<Uuid, String>,
) -> Result<()> {
    if let Some(tenant_id) = event.tenant_id
        && !erased.contains(&tenant_id)
        && let Some(name) = space_tenant::Entity::find_by_id(tenant_id)
            .select_only()
            .column(space_tenant::Column::Name)
            .into_tuple::<String>()
            .one(transaction)
            .await?
    {
        names.insert(tenant_id, name);
    }
    if let Some(space_id) = event.refs.space_id
        && !erased.contains(&space_id)
        && let Some(name) = space::Entity::find_by_id(space_id)
            .select_only()
            .column(space::Column::Name)
            .into_tuple::<String>()
            .one(transaction)
            .await?
    {
        names.insert(space_id, name);
    }
    if let Some(actor) = &event.actor
        && !erased.contains(&actor.person_id)
        && let Some(name) = space_person::Entity::find_by_id(actor.person_id)
            .select_only()
            .column(space_person::Column::Name)
            .into_tuple::<String>()
            .one(transaction)
            .await?
    {
        names.insert(actor.person_id, name);
    }
    if let (Some(space), Some(agent)) = (event.refs.space_id, agent_subject(event))
        && !erased.contains(&space)
        && !erased.contains(&agent)
        && let Some(member) = MemberRepository::builder()
            .connection(transaction)
            .build()
            .by_agent(space, agent)
            .await?
        && let Some(name) = member.agent_name
    {
        names.insert(agent, name);
    }
    Ok(())
}

async fn erased_scopes_for_event(
    transaction: &DatabaseTransaction,
    event: &Event,
    fact_names: &BTreeMap<Uuid, String>,
) -> Result<HashSet<Uuid>> {
    let mut scopes = Vec::new();
    if let Some(account_id) = event.account_id {
        scopes.push(Scope {
            kind: ScopeKind::Account,
            id: account_id,
        });
    }
    if let Some(tenant_id) = event.tenant_id {
        scopes.push(Scope {
            kind: ScopeKind::Tenant,
            id: tenant_id,
        });
    }
    if let Some(space_id) = event.refs.space_id {
        scopes.push(Scope {
            kind: ScopeKind::Space,
            id: space_id,
        });
    }
    if let Some(actor) = &event.actor {
        scopes.push(Scope {
            kind: ScopeKind::Record,
            id: actor.person_id,
        });
        if let Some(agent_id) = actor.agent_id {
            scopes.push(Scope {
                kind: ScopeKind::Record,
                id: agent_id,
            });
        }
    }
    for reference in [&event.refs.record, &event.refs.outermost]
        .into_iter()
        .flatten()
    {
        scopes.push(Scope {
            kind: target_scope_kind(&reference.kind),
            id: reference.id,
        });
    }
    for &id in fact_names.keys() {
        push_fact_key_scopes(id, &mut scopes);
    }
    let tombstones = covering_tombstones(transaction, &scopes).await?;
    Ok(tombstones
        .into_iter()
        .filter(|tombstone| {
            matches!(
                tombstone.cause,
                ErasureCause::Erasure | ErasureCause::Removal
            )
        })
        .map(|tombstone| tombstone.scope.id)
        .collect())
}

async fn keep_reference_name(
    transaction: &DatabaseTransaction,
    reference: &super::RecordRef,
    names: &mut BTreeMap<Uuid, String>,
) -> Result<()> {
    let resolved = match reference.kind.as_str() {
        "task" => {
            find_column::<space_task::Entity>(transaction, reference.id, space_task::Column::Title)
                .await?
        }
        "file" => {
            find_column::<space_agent_file::Entity>(
                transaction,
                reference.id,
                space_agent_file::Column::FileName,
            )
            .await?
        }
        "knowledge" => knowledge_name(transaction, reference.id).await?,
        "person" => {
            find_column::<space_person::Entity>(
                transaction,
                reference.id,
                space_person::Column::Name,
            )
            .await?
        }
        "space" => {
            find_column::<space::Entity>(transaction, reference.id, space::Column::Name).await?
        }
        "tenant" => {
            find_column::<space_tenant::Entity>(
                transaction,
                reference.id,
                space_tenant::Column::Name,
            )
            .await?
        }
        _ => None,
    };
    if let Some(name) = resolved {
        names.insert(reference.id, name);
    }
    Ok(())
}

async fn find_column<E: EntityTrait>(
    transaction: &DatabaseTransaction,
    id: Uuid,
    column: E::Column,
) -> Result<Option<String>>
where
    <E::PrimaryKey as PrimaryKeyTrait>::ValueType: From<Uuid>,
{
    Ok(E::find_by_id(id)
        .select_only()
        .column(column)
        .into_tuple::<String>()
        .one(transaction)
        .await?)
}

async fn knowledge_name(transaction: &DatabaseTransaction, id: Uuid) -> Result<Option<String>> {
    let row = space_knowledge::Entity::find_by_id(id)
        .select_only()
        .columns([
            space_knowledge::Column::Path,
            space_knowledge::Column::DisplayName,
        ])
        .into_tuple::<(String, Option<String>)>()
        .one(transaction)
        .await?;
    Ok(row.map(|(path, display_name)| display_name_or_derived(&path, display_name.as_deref())))
}

fn agent_subject(event: &Event) -> Option<Uuid> {
    event
        .actor
        .as_ref()
        .and_then(|actor| actor.agent_id)
        .or_else(|| {
            event
                .refs
                .record
                .as_ref()
                .filter(|record| record.kind == "agent")
                .map(|record| record.id)
        })
}
