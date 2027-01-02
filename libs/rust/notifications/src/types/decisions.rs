use std::collections::BTreeMap;
use std::sync::Arc;

use lorebay_core::{DecisionTarget, Event};
use lorebay_messages::{Message, Value as MessageValue, message};
use serde_json::json;

use super::moments::{SPACE_ID, TENANT_ID};
use super::{
    Action, EmailRule, Fields, Link, NotificationClass, NotificationType, RelayCopy, RenderContext,
    RenderedText, TypeHandler, UpdateKind,
};
use crate::{DecisionFacts, messages};

/// The Inbox view for the person an agent recorded a decision for.
pub const DECISIONS_RECORDED_TYPE_KEY: &str = "decisions.recorded";

/// The relayed Question answer view, whose later copies may wait until day end.
pub const DECISIONS_ANSWERED_TYPE_KEY: &str = "decisions.answered";

const REQUEST_ID: &str = "not_me_request_id";
const DECISION_ID: &str = "not_me_decision_id";
const ENTRY_ID: &str = "not_me_entry_id";
const MARK_ID: &str = "not_me_mark_id";
const VERSION: &str = "not_me_version";

pub(super) fn types() -> [NotificationType; 2] {
    [
        (DECISIONS_RECORDED_TYPE_KEY, RelayCopy::On),
        (DECISIONS_ANSWERED_TYPE_KEY, RelayCopy::QuestionAnswer),
    ]
    .map(|(key, relay)| {
        NotificationType::builder()
            .key(key)
            .class(NotificationClass::Transactional)
            .update_kind(Some(UpdateKind::Relayed))
            .email(EmailRule::Never)
            .relay_copy(relay)
            .moments(BTreeMap::new())
            .handler(Arc::new(Recorded))
            .build()
    })
}

pub(crate) fn decision_target(fields: &Fields) -> Option<DecisionTarget> {
    if let Some(mark_id) = fields.uuid(MARK_ID) {
        return Some(DecisionTarget::KnowledgeMark { mark_id });
    }
    if let Some(entry_id) = fields.uuid(ENTRY_ID) {
        return Some(DecisionTarget::Knowledge {
            entry_id,
            version: fields.0.get(VERSION)?.as_i64()?,
        });
    }
    Some(DecisionTarget::Request {
        request_id: fields.uuid(REQUEST_ID)?,
        decision_id: fields.uuid(DECISION_ID)?,
    })
}

/// The operation as an email names it: declining a question dismisses it.
pub(crate) fn worded_operation(decision: &DecisionFacts) -> Option<&str> {
    Some(
        match (
            decision.decision.as_deref()?,
            decision.request_kind.as_str(),
        ) {
            ("decline_request", "question") => "dismiss_question",
            (operation, _) => operation,
        },
    )
}

pub(crate) fn approval_voider(decision: &DecisionFacts) -> Option<&str> {
    (decision.voided && decision.decision.as_deref() == Some("approve_knowledge"))
        .then_some(decision.voided_by.as_deref())
        .flatten()
}

pub(crate) fn named_take_back(text: Message, by: Option<&str>) -> Message {
    match by {
        Some(name) => message!(
            messages,
            "notifications-named-take-back",
            text = MessageValue::Message(text),
            name = MessageValue::Text(name.to_owned())
        ),
        None => text,
    }
}

/// The tool to name beside the agent, unless the agent is already named after it.
pub(crate) fn tool_beside<'a>(
    decision: &'a DecisionFacts,
    agent: &MessageValue,
) -> Option<&'a str> {
    let agent = match agent {
        MessageValue::Text(name) => name.as_str(),
        _ => "",
    };
    lorebay_core::tool_beside(agent, decision.vendor_name.as_deref()?)
}

struct Recorded;

impl TypeHandler for Recorded {
    fn fields(&self, event: &Event) -> Option<Fields> {
        if event.schema_version != 1
            || !matches!(
                event.kind.as_str(),
                "request.acknowledged"
                    | "request.resolved"
                    | "goal.offered"
                    | "task.accepted"
                    | "task.declined"
                    | "task.returned"
                    | "knowledge.approved"
                    | "knowledge.declined"
                    | "knowledge.marked_up_to_date"
            )
        {
            return None;
        }
        let agent = event.actor.as_ref()?.agent_id?;
        event.metadata.get("recorded_for")?.as_str()?;
        let record = event.refs.record.as_ref()?;
        let key = record.key.as_ref()?;
        let mut fields = BTreeMap::from([
            (TENANT_ID.into(), json!(event.tenant_id?)),
            (SPACE_ID.into(), json!(event.refs.space_id?)),
            ("agent_id".into(), json!(agent)),
            (
                format!(
                    "{}_key",
                    if record.kind == "knowledge" {
                        "entry"
                    } else {
                        &record.kind
                    }
                ),
                json!(key),
            ),
        ]);
        if event.kind == "knowledge.approved" {
            fields.insert(ENTRY_ID.into(), json!(record.id));
            fields.insert(VERSION.into(), json!(event.refs.version?));
        } else if event.kind == "knowledge.marked_up_to_date" {
            fields.insert(ENTRY_ID.into(), json!(record.id));
            fields.insert(MARK_ID.into(), event.metadata.get("decision")?.clone());
        } else {
            let request = if matches!(
                event.kind.as_str(),
                "request.acknowledged" | "request.resolved"
            ) {
                Some(json!(record.id))
            } else {
                event.metadata.get("request").cloned()
            };
            if let Some(request) = request {
                fields.insert(REQUEST_ID.into(), request);
                fields.insert(DECISION_ID.into(), event.metadata.get("decision")?.clone());
            }
        }
        Some(Fields(fields))
    }

    fn render(&self, fields: &Fields, context: &RenderContext) -> Option<RenderedText> {
        fields.uuid(TENANT_ID)?;
        fields.uuid("agent_id")?;
        let decision = context.decision.as_deref()?;
        let headline = recorded_headline(decision, context, context.quote.text)?;
        let place = context.names.get(&fields.uuid(SPACE_ID)?)?.clone();
        let target = [
            decision.target_key.as_deref(),
            decision.target_title.as_deref(),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ");
        let line = if target.is_empty() {
            message!(messages, "notifications-relayed-place", place = place)
        } else {
            message!(
                messages,
                "notifications-relayed-target",
                place = place,
                target = MessageValue::Text(target)
            )
        };
        let link = decision.link.clone().map(|url| Link {
            label: message!(messages, "notifications-request-open"),
            url,
        });
        Some(RenderedText {
            subject: recorded_headline(decision, context, context.quote.line)?,
            preheader: None,
            lines: vec![line, headline],
            action: Action::button(link),
        })
    }
}

fn recorded_headline(
    decision: &DecisionFacts,
    context: &RenderContext,
    limit: usize,
) -> Option<Message> {
    let agent = context.name_or(
        decision.agent_id,
        message!(messages, "notifications-someone-first"),
    );
    let agent = match tool_beside(decision, &agent) {
        Some(vendor) => MessageValue::Message(message!(
            messages,
            "notifications-relayed-agent",
            agent = agent,
            vendor = MessageValue::Text(vendor.into())
        )),
        None => agent,
    };
    let operation = worded_operation(decision)?;
    let by = approval_voider(decision);
    let headline = message!(
        messages,
        "notifications-relayed-decision",
        agent = agent,
        operation = MessageValue::Text(operation.into()),
        words = recorded_words(decision, limit),
        voided = MessageValue::Text((decision.voided && by.is_none()).to_string())
    );
    Some(named_take_back(headline, by))
}

fn recorded_words(decision: &DecisionFacts, limit: usize) -> MessageValue {
    if decision.words.is_none() {
        return decision.option_label.as_ref().map_or_else(
            || MessageValue::Message(message!(messages, "notifications-recorded-answer")),
            |option| MessageValue::Text(option.clone()),
        );
    }
    let quote = decision.words.as_deref().unwrap_or_default();
    let words = MessageValue::Text(super::email_quote(quote, limit).unwrap_or_default());
    let message = match decision
        .option_label
        .as_deref()
        .filter(|option| !option.eq_ignore_ascii_case(quote.trim()))
    {
        Some(option) => message!(
            messages,
            "notifications-relayed-option-words",
            option = MessageValue::Text(option.into()),
            words = words
        ),
        None => message!(messages, "notifications-relayed-words", words = words),
    };
    MessageValue::Message(message)
}
