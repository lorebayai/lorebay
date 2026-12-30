use std::collections::BTreeMap;
use std::sync::Arc;

use lorebay_core::{Event, achievement_head, achievement_label};
use lorebay_messages::{Locale, Value as MessageValue, message};
use serde_json::{Value, json};
use url::Url;

use super::moments::{ACTOR_PERSON_ID, SPACE_ID};
use super::{
    Action, EmailRule, Fields, Link, NotificationClass, NotificationType, RenderContext,
    RenderedText, TypeHandler, UpdateKind, moments, open_label,
};
use crate::messages;

const CHECKS_TOTAL: &str = "checks_total";
const CLAIMANT_AGENT_ID: &str = "claimant_agent_id";
const CLAIMANT_COUNT: &str = "claimant_count";
const CLAIMED_COUNT: &str = "claimed_count";
const FAILED_CHECKS: &str = "failed_checks";
const FROM: &str = "from";
const GOAL_ID: &str = "goal_id";
const GOAL_KEY: &str = "goal_key";
const SECOND_CLAIMANT_AGENT_ID: &str = "second_claimant_agent_id";
const TO: &str = "to";

pub(super) fn types() -> [NotificationType; 3] {
    [
        NotificationType::builder()
            .key("goals.changed")
            .class(NotificationClass::Activity { category: None })
            .update_kind(Some(UpdateKind::Goal))
            .email(EmailRule::Never)
            .moments(BTreeMap::from([("goal.health_changed".into(), vec![1])]))
            .handler(Arc::new(GoalNotice::Changed))
            .build(),
        NotificationType::builder()
            .key("goals.offer_declined")
            .class(NotificationClass::Activity { category: None })
            .update_kind(Some(UpdateKind::Goal))
            .email(EmailRule::Never)
            .moments(BTreeMap::from([("goal.offer_declined".into(), vec![1])]))
            .handler(Arc::new(GoalNotice::OfferDeclined))
            .build(),
        NotificationType::builder()
            .key("goals.ready_to_confirm")
            .class(NotificationClass::Activity { category: None })
            .update_kind(Some(UpdateKind::Goal))
            .email(EmailRule::Never)
            .moments(BTreeMap::from([("goal.ready_to_confirm".into(), vec![1])]))
            .handler(Arc::new(GoalNotice::ReadyToConfirm))
            .build(),
    ]
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum GoalNotice {
    Changed,
    OfferDeclined,
    ReadyToConfirm,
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
        let space_id = event.refs.space_id?;
        match self {
            Self::Changed => {
                let goal_key = moments::record_key(event, moments::GOAL_RECORD)?;
                let mut fields = BTreeMap::from([
                    (SPACE_ID.into(), json!(space_id)),
                    (GOAL_ID.into(), json!(record.id)),
                    (GOAL_KEY.into(), json!(goal_key)),
                ]);
                if let Some(to) = health_value(event, TO).filter(|to| Health::parse(to).is_some()) {
                    fields.insert(TO.into(), json!(to));
                    if let Some(failed) = event.metadata.get(FAILED_CHECKS) {
                        fields.insert(FAILED_CHECKS.into(), failed.clone());
                    }
                } else {
                    let from = health_value(event, FROM)?;
                    Health::parse(from)?;
                    fields.insert(FROM.into(), json!(from));
                }
                Some(Fields(fields))
            }
            Self::OfferDeclined => Some(Fields(BTreeMap::from([
                (SPACE_ID.into(), json!(space_id)),
                (GOAL_ID.into(), json!(record.id)),
                (
                    GOAL_KEY.into(),
                    json!(moments::record_key(event, moments::GOAL_RECORD)?),
                ),
                (ACTOR_PERSON_ID.into(), json!(moments::actor_person(event))),
            ]))),
            Self::ReadyToConfirm => ready_fields(event, space_id),
        }
    }

    fn render(&self, fields: &Fields, context: &RenderContext) -> Option<RenderedText> {
        match self {
            Self::Changed => render_changed(fields, context),
            Self::OfferDeclined => render_declined(fields, context),
            Self::ReadyToConfirm => render_ready(fields, context),
        }
    }
}

fn render_declined(fields: &Fields, context: &RenderContext) -> Option<RenderedText> {
    let space_id = fields.uuid(SPACE_ID)?;
    let key = fields.text(GOAL_KEY)?;
    let goal = goal_label(key, context.name_value(fields.uuid(GOAL_ID)));
    let actor = context.name_or(
        fields.optional_uuid(ACTOR_PERSON_ID)?,
        message!(messages, "notifications-someone-first"),
    );
    let words = message!(
        messages,
        "notifications-goal-offer-declined",
        actor = actor,
        goal = goal,
        space = context.space_name(Some(space_id)),
    );
    let key_value = MessageValue::Text(key.into());
    let link = context.space_page(
        space_id,
        &format!("/goals/{key}"),
        open_label(key_value.clone()),
    );
    Some(RenderedText::sentence(
        words,
        Some(Action::open_in_lorebay(key_value, link)),
    ))
}

fn ready_fields(event: &Event, space_id: uuid::Uuid) -> Option<Fields> {
    let goal_key = health_value(event, "key")
        .map(str::to_owned)
        .or_else(|| moments::record_key(event, moments::GOAL_RECORD))?;
    let total = event
        .metadata
        .get(CHECKS_TOTAL)?
        .as_u64()
        .filter(|&n| n > 0)?;
    let claimed = event
        .metadata
        .get(CLAIMED_COUNT)?
        .as_u64()
        .filter(|&n| n <= total)?;
    let claimant_count = event.metadata.get(CLAIMANT_COUNT)?.as_u64()?;
    let mut fields = BTreeMap::from([
        (SPACE_ID.into(), json!(space_id)),
        (GOAL_KEY.into(), json!(goal_key)),
        (CHECKS_TOTAL.into(), json!(total)),
        (CLAIMED_COUNT.into(), json!(claimed)),
        (CLAIMANT_COUNT.into(), json!(claimant_count)),
    ]);
    for key in [CLAIMANT_AGENT_ID, SECOND_CLAIMANT_AGENT_ID] {
        if let Some(value) = event.metadata.get(key) {
            fields.insert(key.into(), value.clone());
        }
    }
    Some(Fields(fields))
}

fn render_changed(fields: &Fields, context: &RenderContext) -> Option<RenderedText> {
    let space_id = fields.uuid(SPACE_ID)?;
    let goal_id = fields.uuid(GOAL_ID)?;
    let key = fields.text(GOAL_KEY)?;
    let space = context.space_name(Some(space_id));
    let goal = goal_label(key, context.name_value(Some(goal_id)));
    let words = if let Some(to) = fields.text(TO) {
        let health = Health::parse(to)?.label();
        if let Some(checks) = failed_checks(fields) {
            message!(
                messages,
                "notifications-goal-health-failed",
                goal = goal,
                health = health,
                checks = checks,
                space = space,
            )
        } else {
            message!(
                messages,
                "notifications-goal-health-changed",
                goal = goal,
                health = health,
                space = space,
            )
        }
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

fn failed_checks(fields: &Fields) -> Option<MessageValue> {
    let keys: Vec<&str> = fields
        .0
        .get(FAILED_CHECKS)?
        .as_array()?
        .iter()
        .filter_map(Value::as_str)
        .collect();
    (!keys.is_empty()).then(|| MessageValue::Text(keys.join(", ")))
}

fn render_ready(fields: &Fields, context: &RenderContext) -> Option<RenderedText> {
    let goal_facts = context.goal.as_ref()?;
    let space_id = fields.uuid(SPACE_ID)?;
    let key = fields.text(GOAL_KEY)?;
    let total = usize::try_from(fields.0.get(CHECKS_TOTAL)?.as_u64()?)
        .ok()
        .filter(|&n| n > 0)?;
    let claimed = usize::try_from(fields.0.get(CLAIMED_COUNT)?.as_u64()?)
        .ok()
        .filter(|&n| n <= total)?;
    let claimant_count = usize::try_from(fields.0.get(CLAIMANT_COUNT)?.as_u64()?).ok()?;
    let mut claimant_names = Vec::new();
    for field in [CLAIMANT_AGENT_ID, SECOND_CLAIMANT_AGENT_ID] {
        if let Some(id) = fields.optional_uuid(field)?
            && let Some(name) = context.name_value(Some(id))
            && let Some(text) = name.render(&Locale::ENGLISH)
        {
            claimant_names.push(text);
        }
    }
    let head = achievement_head(total, claimed, (claimant_count, &claimant_names));
    let summary = MessageValue::Text(achievement_label(&head, claimed, None));
    let space = context.space_name(Some(space_id));
    let goal = goal_label(key, Some(MessageValue::Text(goal_facts.title.clone())));
    let words = message!(
        messages,
        "notifications-goal-ready-to-confirm",
        goal = goal,
        summary = summary,
        space = space,
    );
    let key_value = MessageValue::Text(key.into());
    let link = goal_facts
        .short_link
        .as_deref()
        .and_then(|raw| Url::parse(raw).ok())
        .map(|url| Link {
            label: open_label(key_value.clone()),
            url,
        });
    let action = Action::open_in_lorebay(key_value, link);
    Some(RenderedText::sentence(words, Some(action)))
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
