use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{self, Debug, Formatter};
use std::iter;
use std::sync::Arc;

use anyhow::Result;
use futures_util::future::BoxFuture;
use jiff::tz::TimeZone;
use lorebay_core::{Event, HOME_SURFACE, ProposalFacts};
use lorebay_messages::{AccountLanguage, Locale, Message, Value as MessageValue, message};
use lorebay_types::Surface;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use typed_builder::TypedBuilder;
use url::Url;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::card::Card;
use crate::email::action_url;
use crate::{CommentNoticeFacts, DecisionFacts, GoalNoticeFacts, RequestFacts, messages};

pub use account::{ACCOUNT_CONTENT_ERASED_TYPE_KEY, ACCOUNT_EXPORTED_TYPE_KEY};
pub(crate) use decisions::decision_target;
pub use decisions::{DECISIONS_ANSWERED_TYPE_KEY, DECISIONS_RECORDED_TYPE_KEY};
pub use exports::*;
pub use kind::*;
pub(crate) use knowledge::{PROPOSAL_ID, PROPOSAL_KEY, is_erased, readable_fields};
pub use registry::*;
pub(crate) use requests::{
    ANSWER_NOT_SENT_KEY, WAITING_KEY, format_email_quote, is_question, is_request_type,
    is_waiting_question, large_words, one_line,
};
pub use requests::{QuoteLimits, REQUESTS_ANSWERED_TYPE_KEY, email_quote};
pub use setup_links::*;
pub(crate) use spaces::{
    SPACES_ADDED, SPACES_ARCHIVED, SPACES_FORMER_OWNER_RETURNED, SPACES_GOALS_RECEIVED,
    SPACES_REMOVED, SPACES_REQUESTS_RECEIVED, added_to, addition, is_owner_succession,
};
pub(crate) use tasks::{
    TASKS_FINISHED, delivered_result, failed_task, result_agent, task_activity,
};
pub(crate) use tenancy::REMOVED_FROM_ORG;

/// Releases the account's sign-in and security settings.
pub const SIGN_IN_SECURITY: Surface = Surface("sign_in_security");
/// Releases the account's webhooks.
pub const WEBHOOKS: Surface = Surface("webhooks");

/// Extracts stored fields from a moment and renders them for a reader.
pub trait TypeHandler: Send + Sync {
    /// The fields each recipient's row keeps, or `None` when the event raises nothing.
    fn fields(&self, event: &Event) -> Option<Fields>;

    /// The words of the update and its email, or `None` when the fields cannot be read.
    /// An addressed type has no recipient Profile and omits recipient-zone time of day.
    fn render(&self, fields: &Fields, context: &RenderContext) -> Option<RenderedText>;

    /// What the email shows: its `subject` is the heading under the mail's subject line, and
    /// neither its lines nor its sentence repeat that heading or the button.
    fn email_text(&self, fields: &Fields, context: &RenderContext) -> Option<RenderedText> {
        self.render(fields, context)
    }

    /// The event's recipients this type writes for, when it takes only some of them.
    fn recipients(&self, _event: &Event) -> Option<BTreeSet<Uuid>> {
        None
    }

    /// The record indexed for deletion and purge.
    fn record_id(&self, event: &Event) -> Option<Uuid> {
        event.refs.record.as_ref().map(|record| record.id)
    }

    /// The agent the update is about, for the Inbox's agent filter and the agent's email hour.
    fn agent(&self, event: &Event) -> Option<Uuid> {
        event.actor.as_ref().and_then(|actor| actor.agent_id)
    }

    /// The policy this type applies to an event's stored fields, when it overrides the default.
    fn policy(&self, _fields: &Fields) -> Option<EventPolicy> {
        None
    }
}

/// A notification type's class, Inbox update kind and email rule for one event variant.
#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct EventPolicy {
    pub class: NotificationClass,
    /// How the Inbox files its update. Email-only policies omit a kind.
    #[builder(default = None)]
    pub update_kind: Option<UpdateKind>,
    pub email: EmailRule,
}

/// Looks up the recipient and send state for an addressed email.
pub trait AddressRead: Send + Sync {
    /// The address the event's record holds, read before the consumer's write.
    /// A missing record returns `None`. A partial or failed read returns an error.
    /// Errors carry safe diagnostics without the address.
    fn address<'a>(&'a self, event: &'a Event) -> BoxFuture<'a, Result<Option<String>>>;

    /// Reads the record's current send state, action and transient wording fields on each attempt.
    /// Errors carry safe diagnostics without the action or its secrets.
    fn send<'a>(
        &'a self,
        record_id: Uuid,
        context: &'a RenderContext,
    ) -> BoxFuture<'a, Result<AddressedSend>>;

    /// The one-line reason to use in place of the usual addressed email footer.
    fn reason(&self) -> Option<Message> {
        None
    }
}

/// The current state of a record's email, including any action read only at send.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AddressedSend {
    Ended,
    Owed {
        action: Option<Action>,
        /// Overrides stored fields for wording on this attempt only. Kept in memory and never used for policy.
        fields: Fields,
        /// Display names the record read found for the IDs in its fields.
        names: BTreeMap<Uuid, MessageValue>,
        /// Of whoever the mail is for or on behalf of; the default picks the server's language.
        language: AccountLanguage,
    },
}

/// A kind of notification, declared in one place with its email policy, moments and words.
#[derive(Clone, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct NotificationType {
    /// Names the type for good, in dot-separated lower snake case. A Host's keys carry its prefix.
    pub key: String,
    pub class: NotificationClass,
    /// How the Inbox files its update. Email-only types omit a kind.
    #[builder(default = None)]
    pub update_kind: Option<UpdateKind>,
    pub email: EmailRule,
    /// Additional policies the handler may select per event through `TypeHandler::policy`.
    #[builder(default = Vec::new())]
    pub extra_policies: Vec<EventPolicy>,
    /// The event kinds it takes, each with the schema versions its handler reads.
    pub moments: BTreeMap<String, Vec<i16>>,
    /// The surface that gates its rows. With no surface, every server shows the type.
    #[builder(default = None)]
    pub surface: Option<Surface>,
    /// Whether a decision recorded in a person's name gives that person a relay copy.
    #[builder(default = RelayCopy::default())]
    pub relay_copy: RelayCopy,
    /// Where its rows go, in the event's own scope or in the person's Personal namespace.
    #[builder(default = RowPlace::default())]
    pub row: RowPlace,
    /// For an addressed type, the read that finds the address its event's record holds.
    #[builder(default = None, setter(strip_option))]
    pub address: Option<Arc<dyn AddressRead>>,
    #[builder(setter(!into))]
    pub handler: Arc<dyn TypeHandler>,
}

/// Determines whether a notice can follow an email preference.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NotificationClass {
    Activity { category: Option<Category> },
    Security,
    Transactional,
}

/// A group of activity emails a person can turn on or off together.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    Digest,
    WaitingOnYou,
}

/// Whether a notification type emails its recipients.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EmailRule {
    Always {
        /// The footer's whole sentence, "Lorebay always sends …".
        footer: Message,
        /// The notification settings' entry, such as "your exports"; `None` leaves it unlisted,
        /// as addressed and Security types are.
        listed: Option<Message>,
        pace: EmailPace,
    },
    ByCategory {
        pace: EmailPace,
    },
    Never,
}

/// When the type's email is due.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EmailPace {
    AtOnce,
    Batched,
    Gathered,
    /// Due at once, outside any batching window, and rechecked at send as a request.
    Reminder,
}

/// The scope in which the type writes its rows.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum RowPlace {
    /// An account row for an account event, else a tenant row in the event's tenant.
    #[default]
    EventScope,
    PersonalNamespace,
}

/// Whether the type gives a person a copy of a decision recorded in their name.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum RelayCopy {
    #[default]
    Off,
    /// Prompts an email with all outstanding decisions.
    On,
    /// Waits until local midnight when a copy is already owed or sent that day.
    QuestionAnswer,
}

/// The IDs, versions, enumerated values, numbers and recorded keys a type's rows may keep.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct Fields(pub BTreeMap<String, Value>);

/// What rendering knows about the reader and the server.
#[derive(Clone, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RenderContext {
    /// Set for email subjects and headings; Inbox and digest rows keep titles whole.
    #[builder(default = None)]
    pub cut_title: Option<usize>,
    /// The reader's profile time zone, or UTC when unknown.
    pub zone: TimeZone,
    /// The server's HTTPS web origin (HTTP on localhost is allowed), with an optional path prefix.
    /// Account actions omit links when the base is absent or invalid.
    #[builder(default = None)]
    pub web_base: Option<Url>,
    /// Whether each surface is released on this server.
    #[builder(setter(!into))]
    pub released: Arc<dyn Fn(Surface) -> bool + Send + Sync>,
    /// Whether the server's notifier offers `email`.
    pub offers_email: bool,
    /// Display names of the people, agents, spaces, orgs and tokens the fields and request facts name,
    /// by ID, including proposal entry titles.
    #[builder(default = BTreeMap::new())]
    pub names: BTreeMap<Uuid, MessageValue>,
    /// The AI tool's vendor code of each agent or agent sign-in the email marks, by its ID.
    #[builder(default = BTreeMap::new())]
    pub vendor_codes: BTreeMap<Uuid, String>,
    /// The receiving person's ID in the update's organization, when the update has one.
    #[builder(default = None)]
    pub recipient_person_id: Option<Uuid>,
    /// The current authorized path or reason for this proposal update.
    #[builder(default = None)]
    pub proposal: Option<ProposalFacts>,
    /// Each readable space's `namespace/space` web path by space ID.
    #[builder(default = BTreeMap::new())]
    pub space_paths: BTreeMap<Uuid, String>,
    /// What a request or reminder email states, read at send.
    #[builder(default = None)]
    pub request: Option<Box<RequestFacts>>,
    /// The current authorized facts for a comment mention.
    #[builder(default = None)]
    pub comment: Option<Box<CommentNoticeFacts>>,
    /// The current authorized facts for a Reply or Relayed update.
    #[builder(default = None)]
    pub decision: Option<Box<DecisionFacts>>,
    /// The current authorized facts for a goal update.
    #[builder(default = None)]
    pub goal: Option<Box<GoalNoticeFacts>>,
    #[builder(default = TaskNames::default())]
    pub task_names: TaskNames,
    /// The name of the person of the update's agent, set only where the reader is someone else.
    #[builder(default = None)]
    pub agent_person: Option<String>,
    /// How much of someone's words a notice quotes.
    #[builder(default = QuoteLimits::default())]
    pub quote: QuoteLimits,
    /// Reason loaded from `operator_act` when rendering an operator notice.
    #[builder(default = None)]
    pub operator_reason: Option<String>,
}

/// What rendered words call a task.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub enum TaskNames {
    /// Its key, as the Inbox and single emails do.
    #[default]
    Keys,
    /// Its title, as a digest does. A line about one task is left out where the title is `None`.
    Titles(Option<String>),
}

/// The text and optional action of an update or email.
#[derive(Clone, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RenderedText {
    pub subject: Message,
    /// Preview text for HTML email, omitted from the plain-text part.
    #[builder(default = None)]
    pub preheader: Option<Message>,
    pub lines: Vec<Message>,
    #[builder(default = None)]
    pub action: Option<Action>,
}

/// A notice's one action, with its sentence and optional link.
/// With no sentence, the link's label says it all.
#[derive(Clone, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Action {
    #[builder(default = None)]
    pub sentence: Option<Message>,
    #[builder(default = None)]
    pub link: Option<Link>,
}

/// The label and destination of a notice's action link.
#[derive(Clone, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Link {
    pub label: Message,
    pub url: Url,
}

impl Debug for RenderedText {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RenderedText")
            .finish_non_exhaustive()
    }
}

impl Debug for Action {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("Action").finish_non_exhaustive()
    }
}

impl Debug for Link {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("Link").finish_non_exhaustive()
    }
}

impl Fields {
    pub(crate) fn uuid(&self, key: &str) -> Option<Uuid> {
        self.0.get(key)?.as_str()?.parse().ok()
    }

    /// An ID a type stores only sometimes: `Some(None)` when absent or null, `None` when malformed.
    pub(crate) fn optional_uuid(&self, key: &str) -> Option<Option<Uuid>> {
        match self.0.get(key) {
            None | Some(Value::Null) => Some(None),
            Some(value) => value.as_str()?.parse().ok().map(Some),
        }
    }

    pub(crate) fn text(&self, key: &str) -> Option<&str> {
        self.0
            .get(key)?
            .as_str()
            .filter(|text| !text.trim().is_empty())
    }
}

impl TaskNames {
    /// What a line about one task calls it; `None` leaves the line out.
    pub(crate) fn name<'a>(&'a self, key: &'a str) -> Option<&'a str> {
        match self {
            Self::Keys => Some(key),
            Self::Titles(title) => title.as_deref(),
        }
    }
}

impl RenderContext {
    /// The name as a message's value, which mail HTML isolates from the words around it.
    pub(crate) fn name_value(&self, id: Option<Uuid>) -> Option<MessageValue> {
        self.names.get(&id?).cloned()
    }

    /// The name, or `missing` where it can't be read.
    pub(crate) fn name_or(&self, id: Option<Uuid>, missing: Message) -> MessageValue {
        self.name_value(id)
            .unwrap_or(MessageValue::Message(missing))
    }

    pub(crate) fn space_name(&self, id: Option<Uuid>) -> MessageValue {
        self.name_or(id, message!(messages, "notifications-space-gone"))
    }

    pub(crate) fn org_name(&self, id: Option<Uuid>) -> MessageValue {
        self.name_or(id, message!(messages, "notifications-org-gone"))
    }

    /// What a line calls the update's agent: with its person for anyone but them.
    pub(crate) fn agent_name(&self, id: Uuid) -> MessageValue {
        let name = self.name_value(Some(id));
        let Some(person) = self.agent_person.clone() else {
            let missing = message!(messages, "notifications-your-agent");
            return name.unwrap_or(MessageValue::Message(missing));
        };
        let person = MessageValue::Text(person);
        MessageValue::Message(match name {
            Some(agent) => qualified_agent(agent, person),
            None => message!(messages, "notifications-agent-of-unnamed", person = person),
        })
    }

    /// A web link to a path in the tenant's namespace; absent without a web base.
    pub(crate) fn namespace_link(
        &self,
        tenant: Uuid,
        path: &str,
        label: impl Into<Message>,
    ) -> Option<Link> {
        let mut url = action_url(self.web_base.as_ref()?, path)?;
        url.query_pairs_mut()
            .append_pair("namespace", &tenant.to_string());
        Some(Link {
            label: label.into(),
            url,
        })
    }

    pub(crate) fn home_link(&self) -> Option<Link> {
        self.page_link("/", self.start_label())
    }

    /// Names the page the start page opens, which is Home only where Home is released.
    pub(crate) fn start_label(&self) -> Message {
        if (self.released)(HOME_SURFACE) {
            message!(messages, "notifications-open-home")
        } else {
            message!(messages, "notifications-open-inbox")
        }
    }

    pub(crate) fn namespace_page(&self, tenant: Uuid, label: impl Into<Message>) -> Option<Link> {
        self.page_link(&tenant.to_string(), label)
    }

    /// A web link to a page under the space, such as `/tasks/T-4`, or to the space itself.
    pub(crate) fn space_page(
        &self,
        space: Uuid,
        page: &str,
        label: impl Into<Message>,
    ) -> Option<Link> {
        let path = self.space_paths.get(&space)?;
        self.page_link(&format!("{path}{page}"), label)
    }

    fn page_link(&self, path: &str, label: impl Into<Message>) -> Option<Link> {
        let url = action_url(self.web_base.as_ref()?, path)?;
        Some(Link {
            label: label.into(),
            url,
        })
    }
}

impl Action {
    /// The button alone, or the sentence where no link draws one.
    pub(crate) fn button_or(link: Option<Link>, sentence: impl Into<Message>) -> Self {
        let sentence = match link {
            Some(_) => None,
            None => Some(sentence.into()),
        };
        Self { sentence, link }
    }

    /// The link beside a sentence that says what to open in Lorebay.
    pub(crate) fn open_in_lorebay(name: MessageValue, link: Option<Link>) -> Self {
        let sentence = message!(messages, "notifications-open-in-lorebay", name = name);
        Self {
            sentence: Some(sentence),
            link,
        }
    }

    /// A button that needs no sentence beside it; none without a link.
    pub(crate) fn button(link: Option<Link>) -> Option<Self> {
        link.map(|link| Self {
            sentence: None,
            link: Some(link),
        })
    }
}

impl RenderedText {
    /// The lines, without a first one that only repeats the heading above it.
    pub(crate) fn body_lines(&self, locale: &Locale) -> &[Message] {
        match self.lines.split_first() {
            Some((first, rest))
                if first
                    .render_notice(locale)
                    .is_some_and(|first| Some(first) == self.subject.render_notice(locale)) =>
            {
                rest
            }
            _ => &self.lines,
        }
    }

    pub(crate) fn sentence(words: Message, action: Option<Action>) -> Self {
        Self {
            subject: words.clone(),
            preheader: None,
            lines: vec![words],
            action,
        }
    }
}

impl RelayCopy {
    pub(crate) fn enabled(self) -> bool {
        self != Self::Off
    }
}

impl NotificationType {
    /// The type's baseline policy when no per-event override is selected.
    pub fn default_policy(&self) -> EventPolicy {
        EventPolicy {
            class: self.class,
            update_kind: self.update_kind.clone(),
            email: self.email.clone(),
        }
    }

    /// The baseline policy followed by every declared extra policy.
    pub fn all_policies(&self) -> impl Iterator<Item = EventPolicy> + '_ {
        iter::once(self.default_policy()).chain(self.extra_policies.iter().cloned())
    }

    /// Resolves the declared policy for these fields, rejecting undeclared overrides.
    pub fn policy_for(&self, fields: &Fields) -> Option<EventPolicy> {
        match self.handler.policy(fields) {
            None => Some(self.default_policy()),
            Some(policy) => self
                .all_policies()
                .any(|declared| declared == policy)
                .then_some(policy),
        }
    }
}

impl Debug for NotificationType {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("NotificationType")
            .field("key", &self.key)
            .field("class", &self.class)
            .field("update_kind", &self.update_kind)
            .field("email", &self.email)
            .field("extra_policies", &self.extra_policies)
            .field("moments", &self.moments)
            .field("surface", &self.surface)
            .field("relay_copy", &self.relay_copy)
            .finish_non_exhaustive()
    }
}

impl Category {
    /// The stable key used in preferences and unsubscribe tokens.
    pub const fn key(self) -> &'static str {
        match self {
            Self::Digest => "digest",
            Self::WaitingOnYou => "waiting_on_you",
        }
    }
}

impl EmailRule {
    pub(crate) const fn pace(&self) -> Option<EmailPace> {
        match self {
            Self::Always { pace, .. } | Self::ByCategory { pace } => Some(*pace),
            Self::Never => None,
        }
    }
}

impl Debug for RenderContext {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RenderContext")
            .field("zone", &self.zone)
            .field("has_web_base", &self.web_base.is_some())
            .field("offers_email", &self.offers_email)
            .finish_non_exhaustive()
    }
}

/// What a reader calls another person's agent, such as "Dana's Harbor".
pub fn qualified_agent(agent: MessageValue, person: MessageValue) -> Message {
    message!(
        messages,
        "notifications-agent-of",
        agent = agent,
        person = person,
    )
}

/// What a person's own org is called, such as "Dana Lee's org".
pub fn personal_org(person: MessageValue) -> Message {
    message!(messages, "notifications-personal-org", person = person)
}

/// The label of a button that opens `name`.
pub(crate) fn open_label(name: MessageValue) -> Message {
    message!(messages, "notifications-open", name = name)
}

/// The card of an email built around one large line; `None` for the rest.
pub(crate) fn email_card(type_key: &str, fields: &Fields, context: &RenderContext) -> Option<Card> {
    requests::card(type_key, fields, context)
        .or_else(|| account::card(type_key, fields, context))
        .or_else(|| agents::card(type_key, fields, context))
}

pub(super) fn activity_policy(update_kind: UpdateKind) -> EventPolicy {
    EventPolicy::builder()
        .class(NotificationClass::Activity { category: None })
        .update_kind(Some(update_kind))
        .email(EmailRule::Never)
        .build()
}

/// Core's declarations in registration order.
pub fn core_types() -> Vec<NotificationType> {
    let mut types = account::types();
    types.extend(exports::types());
    types.extend(tenancy::types());
    types.extend(spaces::types());
    types.extend(goals::types());
    types.extend(tasks::types());
    types.extend(knowledge::types());
    types.extend(comments::types());
    types.extend(agents::types());
    types.extend(tokens::types());
    types.extend(requests::types());
    types.extend(decisions::types());
    types
}

/// Agent notices keep occurrence names; other notices prefer current names.
/// The Inbox's reader merges these the same way before it renders.
pub fn with_moment_facts(
    type_key: &str,
    mut current: BTreeMap<Uuid, MessageValue>,
    kept: Option<&BTreeMap<Uuid, MessageValue>>,
) -> BTreeMap<Uuid, MessageValue> {
    for (id, name) in kept.into_iter().flatten() {
        if type_key.starts_with("agents.") {
            current.insert(*id, name.clone());
        } else {
            current.entry(*id).or_insert_with(|| name.clone());
        }
    }
    current
}

mod account;
mod agents;
mod comments;
mod decisions;
pub(crate) use decisions::{approval_voider, named_take_back, worded_operation};
mod exports;
mod goals;
pub(crate) use comments::COMMENT_MENTIONED;
mod kind;
mod knowledge;
mod moments;
mod registry;
mod requests;
mod setup_links;
mod spaces;
mod tasks;
mod tenancy;
mod tokens;
