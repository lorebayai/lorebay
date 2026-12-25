use std::collections::BTreeMap;
use std::sync::Arc;

use lorebay_core::{COMMENTS_SURFACE, Event};
use serde_json::json;
use uuid::Uuid;

use super::{
    Action, EmailRule, Fields, Link, NotificationClass, NotificationType, RenderContext,
    RenderedText, TypeHandler, UpdateKind,
};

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
        let record = match fields.text("record_kind")? {
            "result" => format!("{}'s result", context.task_names.name(key)?),
            "proposal" => format!(
                "a change to {key} ({})",
                fields.text("proposal_request_key")?
            ),
            "entry" | "file" => key.to_owned(),
            _ => return None,
        };
        let actor = context
            .name(fields.uuid("actor_person_id"))
            .unwrap_or("A former member");
        let space = context.name(fields.uuid("space_id"))?;
        let sentence = if facts.erased {
            format!("A comment that mentioned you on {record} was erased · {space}")
        } else {
            format!("{actor} mentioned you in a comment on {record} · {space}")
        };
        let action = facts.link.clone().map(|url| Action {
            sentence: Some(format!("Open {key} in Lorebay.").into()),
            link: Some(Link {
                label: format!("Open {key}").into(),
                url,
            }),
        });
        let mut text = RenderedText::sentence(sentence.into(), action);
        text.lines
            .extend(facts.removal_tombstone.clone().map(Into::into));
        text.lines.extend(
            facts
                .quote
                .as_ref()
                .map(|quote| format!("“{quote}”").into()),
        );
        Some(text)
    }
}
