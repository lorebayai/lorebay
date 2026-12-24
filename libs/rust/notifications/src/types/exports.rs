use std::collections::BTreeMap;
use std::sync::Arc;

use lorebay_core::{EXPORT_READY, Event};
use serde_json::json;

use super::moments::TENANT_ID;
use super::{
    Action, EmailPace, EmailRule, Fields, NotificationClass, NotificationType, RenderContext,
    RenderedText, TypeHandler,
};
use crate::zone::zoned_time;

pub const EXPORT_READY_TYPE_KEY: &str = "exports.ready";

const EXPORT_ID: &str = "export_id";
const EXPIRES_AT: &str = "expires_at";

pub(super) fn types() -> [NotificationType; 1] {
    [NotificationType::builder()
        .key(EXPORT_READY_TYPE_KEY)
        .class(NotificationClass::Transactional)
        .email(EmailRule::Always {
            phrase: "emails about your exports".into(),
            pace: EmailPace::AtOnce,
        })
        .moments(BTreeMap::from([(
            EXPORT_READY.name.into(),
            vec![EXPORT_READY.version],
        )]))
        .handler(Arc::new(Ready))
        .build()]
}

struct Ready;

impl TypeHandler for Ready {
    fn fields(&self, event: &Event) -> Option<Fields> {
        Some(Fields(BTreeMap::from([
            (EXPORT_ID.into(), json!(event.refs.record.as_ref()?.id)),
            (EXPIRES_AT.into(), event.metadata.get(EXPIRES_AT)?.clone()),
            (TENANT_ID.into(), json!(event.tenant_id?)),
        ])))
    }

    /// The names hold the exported space's or org's name under the export's ID.
    fn render(&self, fields: &Fields, context: &RenderContext) -> Option<RenderedText> {
        let export = fields.uuid(EXPORT_ID)?;
        let name = context.name(Some(export))?;
        let until = zoned_time(fields.text(EXPIRES_AT)?.parse().ok()?, &context.zone);
        let link = context.namespace_link(
            fields.uuid(TENANT_ID)?,
            &format!("/web/exports/{export}"),
            "Download the export",
        );
        Some(
            RenderedText::builder()
                .subject(format!("Your export of {name} is ready"))
                .lines(vec![format!("Lorebay keeps it until {until}.")])
                .action(Some(Action::button_or(
                    link,
                    "Open Lorebay to download it.",
                )))
                .build(),
        )
    }
}
