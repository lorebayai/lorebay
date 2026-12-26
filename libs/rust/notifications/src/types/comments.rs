use std::collections::BTreeMap;
use std::sync::Arc;

use jiff::tz::TimeZone;
use lorebay_core::{COMMENTS_SURFACE, CommentNoticeRemoval, Event};
use lorebay_messages::{Message, Value as MessageValue, message};
use serde_json::json;
use uuid::Uuid;

use super::{
    Action, EmailRule, Fields, Link, NotificationClass, NotificationType, RenderContext,
    RenderedText, TypeHandler, UpdateKind, open_label,
};
use crate::messages;
use crate::zone::short_date;

pub(crate) const COMMENT_MENTIONED: &str = "comments.mentioned";

pub(super) fn types() -> [NotificationType; 1] {
    [NotificationType::builder()
        .key(COMMENT_MENTIONED)
        .class(NotificationClass::Activity { category: None })
        .update_kind(Some(UpdateKind::Comment))
        .email(EmailRule::Never)
        .surface(Some(COMMENTS_SURFACE))
        .moments(BTreeMap::from([
            ("comment.added".into(), vec![1]),
            ("comment.edited".into(), vec![1]),
        ]))
        .handler(Arc::new(Mentioned))
        .build()]
}

struct Mentioned;

impl TypeHandler for Mentioned {
    fn fields(&self, event: &Event) -> Option<Fields> {
        let comment = event.refs.record.as_ref().filter(|r| r.kind == "comment")?;
        self.record_id(event)?;
        let mut fields = BTreeMap::from([
            ("space_id".into(), json!(event.refs.space_id?)),
            (
                "actor_person_id".into(),
                json!(event.actor.as_ref()?.person_id),
            ),
            ("comment_id".into(), json!(comment.id)),
        ]);
        for key in ["comment_number", "record_kind", "record_id", "record_key"] {
            fields.insert(key.into(), event.metadata.get(key)?.clone());
        }
        for key in ["proposal_request_key", "version_id"] {
            if let Some(value) = event.metadata.get(key) {
                fields.insert(key.into(), value.clone());
            }
        }
        Some(Fields(fields))
    }

    fn record_id(&self, event: &Event) -> Option<Uuid> {
        event.metadata.get("record_id")?.as_str()?.parse().ok()
    }

    fn render(&self, fields: &Fields, context: &RenderContext) -> Option<RenderedText> {
        let facts = context.comment.as_ref()?;
        let key = fields.text("record_key")?;
        let named = MessageValue::Text(key.into());
        let record = commented_on(fields, context, key)?;
        let missing = message!(messages, "notifications-former-member");
        let actor = context.name_or(fields.uuid("actor_person_id"), missing);
        let space = context.name_value(fields.uuid("space_id"))?;
        let sentence = if facts.erased {
            erased(record, space)
        } else {
            mentioned(record, actor, space)
        };
        let action = facts.link.clone().map(|url| {
            let label = open_label(named.clone());
            Action::open_in_lorebay(named, Some(Link { label, url }))
        });
        let mut text = RenderedText::sentence(sentence, action);
        let removal = facts.removal.as_ref();
        text.lines
            .extend(removal.map(|removal| removal_line(removal, &context.zone)));
        text.lines.extend(facts.quote.as_ref().map(|quote| {
            let quote = MessageValue::Quote(quote.clone());
            message!(messages, "notifications-comment-quote", quote = quote)
        }));
        Some(text)
    }
}

/// The record the comment is on, as the sentence names it.
enum CommentedOn {
    Change {
        entry: MessageValue,
        request: MessageValue,
    },
    /// An entry or a file, by its key.
    Keyed(MessageValue),
    /// The result of a task.
    Result(MessageValue),
}

fn commented_on(fields: &Fields, context: &RenderContext, key: &str) -> Option<CommentedOn> {
    let text = |words: &str| MessageValue::Text(words.into());
    Some(match fields.text("record_kind")? {
        "result" => CommentedOn::Result(text(context.task_names.name(key)?)),
        "proposal" => CommentedOn::Change {
            entry: text(key),
            request: text(fields.text("proposal_request_key")?),
        },
        "entry" | "file" => CommentedOn::Keyed(text(key)),
        _ => return None,
    })
}

fn mentioned(on: CommentedOn, actor: MessageValue, space: MessageValue) -> Message {
    match on {
        CommentedOn::Keyed(record) => message!(
            messages,
            "notifications-comment-mentioned",
            actor = actor,
            record = record,
            space = space,
        ),
        CommentedOn::Result(task) => message!(
            messages,
            "notifications-comment-mentioned-result",
            actor = actor,
            task = task,
            space = space,
        ),
        CommentedOn::Change { entry, request } => message!(
            messages,
            "notifications-comment-mentioned-change",
            actor = actor,
            entry = entry,
            request = request,
            space = space,
        ),
    }
}

fn erased(on: CommentedOn, space: MessageValue) -> Message {
    match on {
        CommentedOn::Keyed(record) => message!(
            messages,
            "notifications-comment-erased",
            record = record,
            space = space,
        ),
        CommentedOn::Result(task) => message!(
            messages,
            "notifications-comment-erased-result",
            task = task,
            space = space,
        ),
        CommentedOn::Change { entry, request } => message!(
            messages,
            "notifications-comment-erased-change",
            entry = entry,
            request = request,
            space = space,
        ),
    }
}

fn removal_line(removal: &CommentNoticeRemoval, zone: &TimeZone) -> Message {
    let date = removal.at.map(|at| short_date(at, zone));
    match (removal.by.clone(), date) {
        (Some(name), Some(date)) => message!(
            messages,
            "notifications-comment-removed-by",
            name = MessageValue::Text(name),
            date = date,
        ),
        (None, Some(date)) => {
            message!(messages, "notifications-comment-removed-on", date = date)
        }
        (_, None) => message!(messages, "notifications-comment-removed"),
    }
}
