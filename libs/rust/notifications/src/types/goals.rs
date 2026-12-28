use std::collections::BTreeMap;
use std::sync::Arc;

use lorebay_core::Event;
use lorebay_messages::{Value as MessageValue, message};
use serde_json::{Value, json};

use super::moments::SPACE_ID;
use super::{
    Action, EmailRule, Fields, NotificationClass, NotificationType, RenderContext, RenderedText,
    TypeHandler, UpdateKind, moments, open_label,
};
use crate::messages;

const FROM: &str = "from";
const GOAL_ID: &str = "goal_id";
const GOAL_KEY: &str = "goal_key";
const TO: &str = "to";

pub(super) fn types() -> [NotificationType; 1] {
    [NotificationType::builder()
        .key("goals.changed")
        .class(NotificationClass::Activity { category: None })
        .update_kind(Some(UpdateKind::Goal))
        .email(EmailRule::Never)
        .moments(BTreeMap::from([("goal.health_changed".into(), vec![1])]))
        .handler(Arc::new(GoalNotice::Changed))
        .build()]
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum GoalNotice {
    Changed,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Health {
    AtRisk,
    OffTrack,
}

impl Health {
    fn parse(value: &str) -> Option<Self> {
        match value {
            "at_risk" => Some(Self::AtRisk),
            "off_track" => Some(Self::OffTrack),
            _ => None,
        }
    }

    fn label(self) -> MessageValue {
        MessageValue::Message(match self {
            Self::AtRisk => message!(messages, "notifications-goal-health-at-risk"),
            Self::OffTrack => message!(messages, "notifications-goal-health-off-track"),
        })
    }
}

impl TypeHandler for GoalNotice {
    fn fields(&self, event: &Event) -> Option<Fields> {
        let record = event
            .refs
            .record
            .as_ref()
            .filter(|record| record.kind == moments::GOAL_RECORD)?;
        let goal_key = moments::record_key(event, moments::GOAL_RECORD)?;
        let mut fields = BTreeMap::from([
            (SPACE_ID.into(), json!(event.refs.space_id?)),
            (GOAL_ID.into(), json!(record.id)),
            (GOAL_KEY.into(), json!(goal_key)),
        ]);
        if let Some(to) = health_value(event, TO).filter(|to| Health::parse(to).is_some()) {
            fields.insert(TO.into(), json!(to));
        } else {
            let from = health_value(event, FROM)?;
            Health::parse(from)?;
            fields.insert(FROM.into(), json!(from));
        }
        Some(Fields(fields))
    }

    fn render(&self, fields: &Fields, context: &RenderContext) -> Option<RenderedText> {
        let space_id = fields.uuid(SPACE_ID)?;
        let goal_id = fields.uuid(GOAL_ID)?;
        let key = fields.text(GOAL_KEY)?;
        let space = context.space_name(Some(space_id));
        let goal = goal_label(key, context.name_value(Some(goal_id)));
        let words = if let Some(to) = fields.text(TO) {
            let health = Health::parse(to)?.label();
            message!(
                messages,
                "notifications-goal-health-changed",
                goal = goal,
                health = health,
                space = space,
            )
        } else {
            let health = Health::parse(fields.text(FROM)?)?.label();
            message!(
                messages,
                "notifications-goal-health-cleared",
                goal = goal,
                health = health,
                space = space,
            )
        };
        let key_value = MessageValue::Text(key.into());
        let link = context.space_page(
            space_id,
            &format!("/goals/{key}"),
            open_label(key_value.clone()),
        );
        let action = Action::open_in_lorebay(key_value, link);
        Some(RenderedText::sentence(words, Some(action)))
    }
}

fn health_value<'a>(event: &'a Event, key: &str) -> Option<&'a str> {
    event
        .metadata
        .get(key)
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
}

fn goal_label(key: &str, title: Option<MessageValue>) -> MessageValue {
    match title {
        Some(MessageValue::Text(title)) if !title.trim().is_empty() => {
            MessageValue::Text(format!("{key} {title}"))
        }
        _ => MessageValue::Text(key.into()),
    }
}
