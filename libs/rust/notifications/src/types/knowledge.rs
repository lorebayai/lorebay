use std::collections::BTreeMap;
use std::sync::Arc;

use lorebay_core::Event;
use serde_json::{Value, json};
use uuid::Uuid;

use super::moments::{ACTOR_PERSON_ID, AGENT_ID, SPACE_ID};
use super::{
    Action, EmailRule, Fields, NotificationClass, NotificationType, RenderContext, RenderedText,
    TypeHandler, UpdateKind, moments,
};

const ENTRY_KEY: &str = "entry_key";
pub(crate) const KNOWLEDGE_DECLINED: &str = "knowledge.declined";
/// The proposal's request: Core names under its ID why it was declined, or the approved entry's path.
pub(crate) const PROPOSAL_ID: &str = "proposal_id";
pub(crate) const PROPOSAL_KEY: &str = "proposal_key";
/// The ID Core names with the entry's title: the entry's own, or the declining decision's.
const TITLE_ID: &str = "title_id";

/// Core names a proposal's entry title only while its proposal, request and entry are all kept.
pub(crate) fn names_proposal(fields: &Fields, names: &BTreeMap<Uuid, String>) -> bool {
    fields
        .uuid(TITLE_ID)
        .is_some_and(|id| names.contains_key(&id))
}

/// What became of a proposal, told to its proposer.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Outcome {
    Approved,
    Declined,
    OutOfDate,
}

pub(super) fn types() -> [NotificationType; 3] {
    [
        notice("knowledge.approved", Outcome::Approved),
        notice(KNOWLEDGE_DECLINED, Outcome::Declined),
        notice("knowledge.out_of_date", Outcome::OutOfDate),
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
        if *self == Self::OutOfDate {
            let metadata = |key| event.metadata.get(key).and_then(Value::as_str);
            if let Some((id, key)) = metadata("proposal_request").zip(metadata(PROPOSAL_KEY)) {
                fields.insert(PROPOSAL_ID.into(), json!(id));
                fields.insert(PROPOSAL_KEY.into(), json!(key));
            }
        } else {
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
        let space = context
            .name(Some(space_id))
            .unwrap_or("a space you were in");
        let key = match self {
            Self::OutOfDate => Some(fields.text(ENTRY_KEY)?),
            Self::Approved | Self::Declined => None,
        };
        // Out-of-date rows written without `title_id` name their entry by key.
        let title_id = match self {
            Self::OutOfDate => fields.optional_uuid(TITLE_ID)?,
            Self::Approved | Self::Declined => Some(fields.uuid(TITLE_ID)?),
        };
        let title = context.name(title_id).or(key);
        let to = title.map_or_else(String::new, |title| format!(" to {title}"));
        let actor = context
            .name(fields.optional_uuid(ACTOR_PERSON_ID)?)
            .unwrap_or("Someone");
        let words = match self {
            Self::Approved => {
                let whose = whose(fields, context, "your")?;
                format!("{actor} approved {whose} change{to} · {space}")
            }
            Self::Declined => {
                let why = context.name(fields.uuid(PROPOSAL_ID));
                let why = why.map_or_else(String::new, |why| format!(": \"{why}\""));
                let whose = whose(fields, context, "your")?;
                format!("{actor} declined {whose} change{to}{why} · {space}")
            }
            Self::OutOfDate => {
                let on = title.map_or_else(String::new, |title| format!(" on {title}"));
                let whose = whose(fields, context, "Your")?;
                format!(
                    "{whose} proposal{on} needs redoing: another version landed first · {space}"
                )
            }
        };
        let action = self.opening(fields, context, (space_id, title))?;
        Some(RenderedText::sentence(words, Some(action)))
    }
}

impl Outcome {
    /// Opens the approved entry, or else the proposal at its request.
    fn opening(
        self,
        fields: &Fields,
        context: &RenderContext,
        (space_id, title): (Uuid, Option<&str>),
    ) -> Option<Action> {
        let path = (self == Self::Approved)
            .then(|| context.name(fields.uuid(PROPOSAL_ID)))
            .flatten();
        let (name, page, label) = match (fields.text(PROPOSAL_KEY), path.zip(title)) {
            (Some(key), _) => (key, format!("/requests/{key}"), format!("Open {key}")),
            (None, Some((path, title))) => {
                (title, format!("/knowledge/{path}"), format!("Open {title}"))
            }
            (None, None) => (
                fields.text(ENTRY_KEY).unwrap_or("Knowledge"),
                "/knowledge".into(),
                "Open Knowledge".into(),
            ),
        };
        Some(Action {
            sentence: format!("Open {name} in Lorebay."),
            link: context.space_page(space_id, &page, label),
        })
    }
}

/// Whose change it was: the reader's own, or their agent's.
fn whose(fields: &Fields, context: &RenderContext, your: &str) -> Option<String> {
    Some(match fields.optional_uuid(AGENT_ID)? {
        Some(agent) => {
            let agent = context.name(Some(agent));
            agent.map_or_else(|| format!("{your} agent's"), |agent| format!("{agent}'s"))
        }
        None => your.into(),
    })
}
