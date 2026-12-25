use lorebay_messages::{Message, message};
use typed_builder::TypedBuilder;

use crate::messages;

/// The update kind a type files under in the Inbox.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum UpdateKind {
    Answer,
    Comment,
    Goal,
    Host(HostKind),
    Knowledge,
    Org,
    Relayed,
    Result,
    Security,
    Space,
    Task,
}

/// A Host's own Inbox update kind.
#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct HostKind {
    /// The stable, Host-prefixed key stored with each update.
    pub key: String,
    /// The words shown for the kind in the Inbox.
    pub label: Message,
    /// The Inbox filter that includes this kind.
    pub group: KindGroup,
}

/// One of the All tab's five Inbox kind filters.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KindGroup {
    Goals,
    PeopleAndSpaces,
    Requests,
    ResultsAndTasks,
    Security,
}

impl UpdateKind {
    /// The stable key kept in each Inbox row.
    pub fn key(&self) -> &str {
        match self {
            Self::Answer => "answer",
            Self::Comment => "comment",
            Self::Goal => "goal",
            Self::Host(kind) => &kind.key,
            Self::Knowledge => "knowledge",
            Self::Org => "org",
            Self::Relayed => "relayed",
            Self::Result => "result",
            Self::Security => "security",
            Self::Space => "space",
            Self::Task => "task",
        }
    }

    /// The kind label shown in the Inbox.
    pub fn label(&self) -> Message {
        match self {
            Self::Answer => message!(messages, "notifications-kind-answer"),
            Self::Comment => message!(messages, "notifications-kind-comment"),
            Self::Goal => message!(messages, "notifications-kind-goal"),
            Self::Host(kind) => kind.label.clone(),
            Self::Knowledge => message!(messages, "notifications-kind-knowledge"),
            Self::Org => message!(messages, "notifications-kind-org"),
            Self::Relayed => message!(messages, "notifications-kind-relayed"),
            Self::Result => message!(messages, "notifications-kind-result"),
            Self::Security => message!(messages, "notifications-kind-security"),
            Self::Space => message!(messages, "notifications-kind-space"),
            Self::Task => message!(messages, "notifications-kind-task"),
        }
    }

    /// The Inbox filter that includes this kind.
    pub const fn group(&self) -> KindGroup {
        match self {
            Self::Answer | Self::Relayed => KindGroup::Requests,
            Self::Comment | Self::Org | Self::Space => KindGroup::PeopleAndSpaces,
            Self::Goal => KindGroup::Goals,
            Self::Host(kind) => kind.group,
            Self::Knowledge | Self::Result | Self::Task => KindGroup::ResultsAndTasks,
            Self::Security => KindGroup::Security,
        }
    }
}

impl KindGroup {
    /// The stable key a caller uses to filter Inbox updates.
    pub const fn key(self) -> &'static str {
        match self {
            Self::Goals => "goals",
            Self::PeopleAndSpaces => "people_and_spaces",
            Self::Requests => "requests",
            Self::ResultsAndTasks => "results_and_tasks",
            Self::Security => "security",
        }
    }
}
