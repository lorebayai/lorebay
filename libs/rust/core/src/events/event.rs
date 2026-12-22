use chrono::{DateTime, Utc};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::Position;
use crate::StorageTotals;

/// Metadata key naming a tenant's creating account, or null for accountless creation.
pub const CREATOR_ACCOUNT_ID: &str = "creator_account_id";
/// Metadata key of `request.held` and `request.hold_taken_back`: the holder's account, whose live
/// stream alone hears of them; null where no account is linked.
pub const HOLDER_ACCOUNT_ID: &str = "holder_account_id";
/// Metadata key of a `file.version_deleted` event: `true` when Core authorized the actor as the space's Owner in that write.
pub const OWNER_AUTHORIZED: &str = "owner_authorized";
/// A request's personal asker, or null for an agent's request.
pub(crate) const REQUEST_ASKER: &str = "asker";
/// The request's asking agent, or null for a person's request.
pub(crate) const REQUEST_ASKER_AGENT: &str = "asker_agent";
/// The person a request waits on after this event, or null when it no longer waits.
pub(crate) const REQUEST_WAITS_ON_AFTER: &str = "waits_on_after";
/// Metadata key holding a task target's public ID so deleted tasks retain their public identity in audit views.
pub const TARGET_PUBLIC_ID: &str = "target_public_id";
/// Metadata key naming the created tenant's kind: `org` or `personal`.
pub const TENANT_KIND: &str = "tenant_kind";

/// A recorded change carrying references, attribution, timing, and routing facts.
/// Producers must keep record text and secrets out of events, including metadata.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Event {
    /// A UUIDv7.
    pub id: Uuid,
    /// `<object>.<what>`, such as `task.created`.
    pub kind: String,
    /// The kind's schema version, at least 1.
    pub schema_version: i16,
    /// The write operation's name, such as `CreateTask`.
    pub operation: String,
    /// The append assigns this position. Log readers can resume here once it enters the committed prefix.
    #[builder(default = Position::START)]
    pub position: Position,
    pub occurred_at: DateTime<Utc>,
    /// `None` for an account's own events, such as `account.deleted`.
    #[builder(default = None)]
    #[serde(rename = "tenant")]
    pub tenant_id: Option<Uuid>,
    /// The account ID for an account's own event.
    #[builder(default = None)]
    #[serde(rename = "account")]
    pub account_id: Option<Uuid>,
    /// `None` for a job write that applies no person's act.
    #[builder(default = None)]
    pub actor: Option<Actor>,
    #[builder(default = Refs::default())]
    pub refs: Refs,
    /// Storage totals for in-write consumers only. Omitted from the log and serialized events.
    #[serde(skip)]
    #[builder(default = None)]
    pub deleted_space: Option<StorageTotals>,
    #[builder(default = None)]
    pub states: Option<States>,
    /// The person IDs a moment is for, in ascending order.
    #[builder(default = Vec::new())]
    pub recipients: Vec<Uuid>,
    #[builder(default = Map::new())]
    pub metadata: Map<String, Value>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Actor {
    pub kind: ActorKind,
    /// The person, or the agent's sponsor.
    pub person_id: Uuid,
    #[builder(default = None)]
    pub agent_id: Option<Uuid>,
    #[builder(default = None)]
    #[serde(rename = "sign_in")]
    pub sign_in_id: Option<Uuid>,
    #[builder(default = None)]
    #[serde(rename = "token")]
    pub token_id: Option<Uuid>,
    pub channel: ActorChannel,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ActorKind {
    Agent,
    Person,
}

/// `Web` is the browser app and `WebApi` is a direct Web API call.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ActorChannel {
    Cli,
    Mcp,
    Web,
    WebApi,
}

/// The scopes of an event's object. Empty refs serialize as null.
#[derive(Clone, Debug, Default, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Refs {
    #[builder(default = None)]
    pub space_id: Option<Uuid>,
    #[builder(default = None)]
    pub record: Option<RecordRef>,
    #[builder(default = None)]
    pub outermost: Option<RecordRef>,
    #[builder(default = None)]
    pub version: Option<i64>,
}

/// `key` and `token` are set only where a consumer shows them.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RecordRef {
    pub kind: String,
    pub id: Uuid,
    #[builder(default = None)]
    pub key: Option<String>,
    #[builder(default = None)]
    pub token: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct States {
    #[builder(default = None)]
    pub before: Option<String>,
    #[builder(default = None)]
    pub after: Option<String>,
}

impl Event {
    /// The part of the kind before the first dot.
    pub fn object(&self) -> &str {
        self.kind
            .split_once('.')
            .map_or(self.kind.as_str(), |(object, _)| object)
    }
}

impl Serialize for Refs {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if self == &Self::default() {
            serializer.serialize_none()
        } else {
            serializer.serialize_some(&RefsObjectRef(self))
        }
    }
}

impl<'de> Deserialize<'de> for Refs {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Option::<RefsObject>::deserialize(deserializer)
            .map(|refs| refs.map_or_else(Self::default, |object| object.0))
    }
}

#[derive(Deserialize)]
#[serde(transparent)]
struct RefsObject(#[serde(with = "RefsFields")] Refs);

#[derive(Serialize)]
#[serde(transparent)]
struct RefsObjectRef<'a>(#[serde(with = "RefsFields")] &'a Refs);

#[derive(Deserialize, Serialize)]
#[serde(remote = "Refs")]
struct RefsFields {
    #[serde(rename = "space")]
    space_id: Option<Uuid>,
    record: Option<RecordRef>,
    outermost: Option<RecordRef>,
    version: Option<i64>,
}
