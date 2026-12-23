use std::collections::BTreeMap;
use std::sync::Arc;

use lorebay_core::Event;
use serde_json::json;
use uuid::Uuid;

use super::moments::SPACE_ID;
use super::{
    Action, EmailRule, Fields, NotificationClass, NotificationType, RenderContext, RenderedText,
    TypeHandler, UpdateKind, moments,
};

const ENTRY_KEY: &str = "entry_key";

pub(super) fn types() -> [NotificationType; 1] {
    [NotificationType::builder()
        .key("knowledge.out_of_date")
        .class(NotificationClass::Activity { category: None })
        .update_kind(Some(UpdateKind::Knowledge))
        .email(EmailRule::Never)
        .moments(BTreeMap::from([("knowledge.out_of_date".into(), vec![1])]))
        .handler(Arc::new(OutOfDate))
        .build()]
}

struct OutOfDate;

impl TypeHandler for OutOfDate {
    fn fields(&self, event: &Event) -> Option<Fields> {
        Some(Fields(BTreeMap::from([
            (SPACE_ID.into(), json!(event.refs.space_id?)),
            (
                ENTRY_KEY.into(),
                json!(moments::record_key(event, moments::KNOWLEDGE_RECORD)?),
            ),
        ])))
    }

    fn agent(&self, event: &Event) -> Option<Uuid> {
        moments::agent(event)
    }

    fn render(&self, fields: &Fields, context: &RenderContext) -> Option<RenderedText> {
        let entry = fields.text(ENTRY_KEY)?;
        let space_id = fields.uuid(SPACE_ID)?;
        let space = context
            .name(Some(space_id))
            .unwrap_or("a space you were in");
        let words = format!(
            "Your proposal on {entry} needs redoing: another version landed first · {space}"
        );
        let action = Action {
            sentence: format!("Open {entry} in Lorebay."),
            link: context.space_page(space_id, "/knowledge", "Open Knowledge".into()),
        };
        Some(RenderedText::sentence(words, Some(action)))
    }
}
