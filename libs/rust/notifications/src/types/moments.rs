use lorebay_core::Event;
use serde_json::Value;
use uuid::Uuid;

/// Field names the types store, shared across the type modules.
pub(super) const SPACE_ID: &str = "space_id";
pub(super) const TENANT_ID: &str = "tenant_id";
pub(super) const AGENT_ID: &str = "agent_id";
pub(super) const ACTOR_PERSON_ID: &str = "actor_person_id";
pub(super) const KIND: &str = "kind";
pub(super) const BLOCKING: &str = "blocking";
pub(super) const ASKER_AGENT: &str = "asker_agent";

/// The record kinds the types read from an event's refs.
pub(super) const AGENT_RECORD: &str = "agent";
pub(super) const KNOWLEDGE_RECORD: &str = "knowledge";
pub(super) const PERSON_RECORD: &str = "person";
pub(super) const REQUEST_RECORD: &str = "request";
pub(super) const TASK_RECORD: &str = "task";
pub(super) const TOKEN_RECORD: &str = "token";

/// A task's state after a successful finish.
pub(super) const DONE: &str = "done";
/// A task's state after a failed finish.
pub(super) const FAILED: &str = "failed";

/// The agent a task or proposal moment concerns.
pub(super) const AGENT: &str = "agent";
/// The agent IDs carried by a sign-in moment.
pub(super) const AGENTS: &str = "agents";
/// The task keys a removal canceled.
pub(super) const CANCELED_TASKS: &str = "canceled_tasks";
/// When an unused sign-in will disconnect.
pub(super) const DISCONNECTS_AT: &str = "disconnects_at";
/// A disconnect's or a stopped token's reason code.
pub(super) const REASON: &str = "reason";
/// The goal keys a disconnect released.
pub(super) const RELEASED_GOALS: &str = "released_goals";
/// The planned task keys a disconnect returned.
pub(super) const RETURNED_TASKS: &str = "returned_tasks";
/// Whether a declined join decision answered a server OK.
pub(super) const SERVER_OK: &str = "server_ok";
/// Whether the sign-in's tool mark is verified.
pub(super) const VERIFIED: &str = "verified";
/// The count of pending requests a disconnect withdrew.
pub(super) const WITHDRAWN_REQUESTS: &str = "withdrawn_requests";

/// An agent disconnect a sponsor asked for directly.
pub(super) const DISCONNECTED: &str = "disconnected";
/// An agent disconnect cut off by the archive of a space it worked in.
pub(super) const SPACE_ARCHIVED: &str = "space_archived";
/// An agent disconnect the server's own limit caused.
pub(super) const SERVER_LIMIT: &str = "server_limit";

/// A token stopped because its person left the org.
pub(super) const LEFT_ORG: &str = "left_org";
/// A token stopped because its person left the space.
pub(super) const LEFT_SPACE: &str = "left_space";
/// A token stopped because the space it was for was deleted.
pub(super) const SPACE_DELETED: &str = "space_deleted";
/// A token stopped because a server rule ended it.
pub(super) const SERVER_RULE: &str = "server_rule";

pub(super) fn agent(event: &Event) -> Option<Uuid> {
    [&event.refs.record, &event.refs.outermost]
        .into_iter()
        .flatten()
        .find(|record| record.kind == AGENT_RECORD)
        .map(|record| record.id)
        .or_else(|| {
            event
                .metadata
                .get(AGENT)
                .and_then(Value::as_str)
                .and_then(|id| id.parse().ok())
        })
}

pub(super) fn person(event: &Event) -> Option<Uuid> {
    event
        .refs
        .record
        .as_ref()
        .filter(|record| record.kind == PERSON_RECORD)
        .map(|record| record.id)
}

pub(super) fn record_key(event: &Event, kind: &str) -> Option<String> {
    event
        .refs
        .record
        .as_ref()
        .filter(|record| record.kind == kind)
        .and_then(|record| record.key.clone())
        .filter(|key| !key.trim().is_empty())
}

pub(super) fn token(event: &Event) -> Option<Uuid> {
    event
        .refs
        .record
        .as_ref()
        .filter(|record| record.kind == TOKEN_RECORD)
        .map(|record| record.id)
}

pub(super) fn actor_person(event: &Event) -> Option<Uuid> {
    event.actor.as_ref().map(|actor| actor.person_id)
}
