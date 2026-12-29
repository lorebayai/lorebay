use super::requests::cut;
use std::collections::BTreeMap;
use std::sync::Arc;

use lorebay_core::{Event, KNOWLEDGE_PROPOSAL_ENDED, ProposalFacts};
use lorebay_messages::{Message, Value as MessageValue, message};
use serde_json::{Value, json};
use uuid::Uuid;

use super::moments::{ACTOR_PERSON_ID, AGENT_ID, SPACE_ID};
use super::{
    Action, EmailRule, Fields, NotificationClass, NotificationType, RenderContext, RenderedText,
    TypeHandler, UpdateKind, moments, open_label,
};
use crate::messages;

const ENTRY_KEY: &str = "entry_key";
const KNOWLEDGE_DECLINED: &str = "knowledge.declined";
const KNOWLEDGE_OUT_OF_DATE: &str = "knowledge.out_of_date";
/// The proposal's request, used for Inbox record references.
pub(crate) const PROPOSAL_ID: &str = "proposal_id";
pub(crate) const PROPOSAL_KEY: &str = "proposal_key";
/// The ID Core names with the entry's title: the entry's own, or the declining decision's.
const TITLE_ID: &str = "title_id";
/// Never stored: it marks the fields an erased proposal notice is read with.
const ERASED: &str = "erased";

/// The fields a row is read with. Core names a proposal notice's entry only while its proposal,
/// request and entry are all kept; without that name, nothing stored but the space may show.
pub(crate) fn readable_fields(
    (type_key, record_id): (&str, Option<Uuid>),
    mut fields: Fields,
    names: &BTreeMap<Uuid, MessageValue>,
) -> Fields {
    let notices = [
        "knowledge.approved",
        KNOWLEDGE_DECLINED,
        KNOWLEDGE_OUT_OF_DATE,
        KNOWLEDGE_PROPOSAL_ENDED.name,
    ];
    if !notices.contains(&type_key) {
        return fields;
    }
    // Stored out-of-date rows may lack `title_id`; their record is the entry.
    let title_id = fields.uuid(TITLE_ID).or(record_id);
    if let Some(id) = title_id.filter(|id| names.contains_key(id)) {
        fields.0.insert(TITLE_ID.into(), json!(id));
    } else {
        fields.0.retain(|name, _| name == SPACE_ID);
        fields.0.insert(ERASED.into(), json!(true));
    }
    fields
}

pub(crate) fn is_erased(fields: &Fields) -> bool {
    fields.0.contains_key(ERASED)
}

/// What became of a proposal, told to its proposer.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Outcome {
    Approved,
    Declined,
    EntryRemoved,
    OutOfDate,
}

/// Whose change it was: the reader's own, or their agent's, named where it can be read.
enum Whose {
    Agent(Option<MessageValue>),
    Own,
}

pub(super) fn types() -> [NotificationType; 4] {
    [
        notice("knowledge.approved", Outcome::Approved),
        notice(KNOWLEDGE_DECLINED, Outcome::Declined),
        notice(KNOWLEDGE_OUT_OF_DATE, Outcome::OutOfDate),
        notice(KNOWLEDGE_PROPOSAL_ENDED.name, Outcome::EntryRemoved),
    ]
}

fn notice(key: &str, outcome: Outcome) -> NotificationType {
    NotificationType::builder()
        .key(key)
        .class(NotificationClass::Activity { category: None })
        .update_kind(Some(UpdateKind::Knowledge))
        .email(EmailRule::Never)
        .moments(BTreeMap::from([(key.into(), vec![1])]))
        .handler(Arc::new(outcome))
        .build()
}

impl TypeHandler for Outcome {
    fn fields(&self, event: &Event) -> Option<Fields> {
        let mut fields = BTreeMap::from([(SPACE_ID.into(), json!(event.refs.space_id?))]);
        let record = event.refs.record.as_ref()?;
        if *self == Self::Declined {
            let key = moments::record_key(event, moments::REQUEST_RECORD)?;
            fields.insert(PROPOSAL_ID.into(), json!(record.id));
            fields.insert(PROPOSAL_KEY.into(), json!(key));
            fields.insert(TITLE_ID.into(), event.metadata.get("decision")?.clone());
        } else {
            let key = moments::record_key(event, moments::KNOWLEDGE_RECORD)?;
            fields.insert(ENTRY_KEY.into(), json!(key));
            fields.insert(TITLE_ID.into(), json!(record.id));
        }
        if *self == Self::Approved {
            fields.insert(PROPOSAL_ID.into(), event.metadata.get("request")?.clone());
        }
        if matches!(self, Self::OutOfDate | Self::EntryRemoved) {
            let metadata = |key| event.metadata.get(key).and_then(Value::as_str);
            if let Some((id, key)) = metadata("proposal_request").zip(metadata(PROPOSAL_KEY)) {
                fields.insert(PROPOSAL_ID.into(), json!(id));
                fields.insert(PROPOSAL_KEY.into(), json!(key));
            }
        }
        if *self != Self::OutOfDate {
            fields.insert(ACTOR_PERSON_ID.into(), json!(moments::actor_person(event)));
        }
        fields.insert(AGENT_ID.into(), json!(moments::agent(event)));
        Some(Fields(fields))
    }

    fn agent(&self, event: &Event) -> Option<Uuid> {
        moments::agent(event)
    }

    fn render(&self, fields: &Fields, context: &RenderContext) -> Option<RenderedText> {
        let space_id = fields.uuid(SPACE_ID)?;
        let space = context.space_name(Some(space_id));
        if is_erased(fields) {
            let words = message!(messages, "notifications-proposal-erased", space = space);
            return Some(RenderedText::sentence(words, None));
        }
        let Some(MessageValue::Text(title)) = context.name_value(Some(fields.uuid(TITLE_ID)?))
        else {
            return None;
        };
        let entry = MessageValue::Text(
            context
                .cut_title
                .map_or_else(|| title.clone(), |limit| cut(&title, limit)),
        );
        let actor = context.name_or(
            fields.optional_uuid(ACTOR_PERSON_ID)?,
            message!(messages, "notifications-someone-first"),
        );
        let words = match self {
            Self::Approved if matches!(context.proposal, Some(ProposalFacts::TakenBack)) => {
                message!(
                    messages,
                    "notifications-change-taken-back",
                    actor = actor,
                    title = entry,
                    space = space,
                )
            }
            Self::Approved => approved(Whose::of(fields, context)?, [actor, entry, space]),
            Self::Declined => {
                let why = match &context.proposal {
                    Some(ProposalFacts::Declined { why }) => Some(MessageValue::Quote(why.clone())),
                    _ => None,
                };
                declined(Whose::of(fields, context)?, why, [actor, entry, space])
            }
            Self::OutOfDate => out_of_date(Whose::of(fields, context)?, entry, space),
            Self::EntryRemoved => entry_removed(Whose::of(fields, context)?, [actor, entry, space]),
        };
        let action = self.opening(fields, context, (space_id, &title))?;
        Some(RenderedText::sentence(words, Some(action)))
    }
}

impl Outcome {
    /// Opens the approved entry, or else the proposal at its request.
    fn opening(
        self,
        fields: &Fields,
        context: &RenderContext,
        (space_id, title): (Uuid, &str),
    ) -> Option<Action> {
        let path = match (self, &context.proposal) {
            (Self::Approved, Some(ProposalFacts::Approved { path })) => Some(path),
            _ => None,
        };
        let text = |words: &str| MessageValue::Text(words.into());
        let (name, page, label) = match (fields.text(PROPOSAL_KEY), path) {
            (Some(key), _) => (text(key), format!("/requests/{key}"), open_label(text(key))),
            (None, Some(path)) => (
                text(title),
                format!("/knowledge/{path}"),
                open_label(text(title)),
            ),
            (None, _) => (
                text(fields.text(ENTRY_KEY)?),
                "/knowledge".into(),
                message!(messages, "notifications-open-knowledge"),
            ),
        };
        let link = context.space_page(space_id, &page, label);
        Some(Action::open_in_lorebay(name, link))
    }
}

impl Whose {
    fn of(fields: &Fields, context: &RenderContext) -> Option<Self> {
        Some(match fields.optional_uuid(AGENT_ID)? {
            Some(agent) => Self::Agent(context.name_value(Some(agent))),
            None => Self::Own,
        })
    }
}

fn approved(whose: Whose, [actor, title, space]: [MessageValue; 3]) -> Message {
    match whose {
        Whose::Agent(agent) => message!(
            messages,
            "notifications-change-approved-agent",
            actor = actor,
            agent = agent.unwrap_or_else(your_agent),
            title = title,
            space = space,
        ),
        Whose::Own => message!(
            messages,
            "notifications-change-approved",
            actor = actor,
            title = title,
            space = space,
        ),
    }
}

fn declined(
    whose: Whose,
    why: Option<MessageValue>,
    [actor, title, space]: [MessageValue; 3],
) -> Message {
    match (whose, why) {
        (Whose::Agent(agent), Some(why)) => message!(
            messages,
            "notifications-change-declined-agent-why",
            actor = actor,
            agent = agent.unwrap_or_else(your_agent),
            title = title,
            why = why,
            space = space,
        ),
        (Whose::Agent(agent), None) => message!(
            messages,
            "notifications-change-declined-agent",
            actor = actor,
            agent = agent.unwrap_or_else(your_agent),
            title = title,
            space = space,
        ),
        (Whose::Own, Some(why)) => message!(
            messages,
            "notifications-change-declined-why",
            actor = actor,
            title = title,
            why = why,
            space = space,
        ),
        (Whose::Own, None) => message!(
            messages,
            "notifications-change-declined",
            actor = actor,
            title = title,
            space = space,
        ),
    }
}

fn out_of_date(whose: Whose, title: MessageValue, space: MessageValue) -> Message {
    match whose {
        Whose::Agent(Some(agent)) => message!(
            messages,
            "notifications-proposal-outdated-agent",
            agent = agent,
            title = title,
            space = space,
        ),
        Whose::Agent(None) => message!(
            messages,
            "notifications-proposal-outdated-unnamed-agent",
            title = title,
            space = space,
        ),
        Whose::Own => message!(
            messages,
            "notifications-proposal-outdated",
            title = title,
            space = space,
        ),
    }
}

fn your_agent() -> MessageValue {
    MessageValue::Message(message!(messages, "notifications-your-agent"))
}

fn entry_removed(whose: Whose, [actor, title, space]: [MessageValue; 3]) -> Message {
    match whose {
        Whose::Agent(agent) => message!(
            messages,
            "notifications-change-ended-agent",
            actor = actor,
            agent = agent.unwrap_or_else(your_agent),
            title = title,
            space = space,
        ),
        Whose::Own => message!(
            messages,
            "notifications-change-ended",
            actor = actor,
            title = title,
            space = space,
        ),
    }
}
