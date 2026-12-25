use std::collections::BTreeMap;
use std::sync::Arc;

use lorebay_core::Event;
use lorebay_messages::{Message, Value as MessageValue, message};
use serde_json::{Value, json};

use super::moments::{SPACE_ID, TENANT_ID};
use super::{
    Action, EmailRule, Fields, NotificationClass, NotificationType, RenderContext, RenderedText,
    TypeHandler, UpdateKind, moments,
};
use crate::messages;

const TOKEN_ID: &str = "token_id";

pub(super) fn types() -> [NotificationType; 1] {
    [NotificationType::builder()
        .key("tokens.stopped")
        .class(NotificationClass::Transactional)
        .update_kind(Some(UpdateKind::Security))
        .email(EmailRule::Never)
        .moments(BTreeMap::from([("token.stopped".into(), vec![1])]))
        .handler(Arc::new(Stopped))
        .build()]
}

struct Stopped;

impl TypeHandler for Stopped {
    fn fields(&self, event: &Event) -> Option<Fields> {
        let token = moments::token(event)?;
        let reason = event
            .metadata
            .get(moments::REASON)
            .and_then(Value::as_str)
            .filter(|code| {
                matches!(
                    *code,
                    moments::LEFT_ORG
                        | moments::LEFT_SPACE
                        | moments::SPACE_DELETED
                        | moments::SERVER_RULE
                )
            });
        let mut fields = BTreeMap::from([
            (TOKEN_ID.into(), json!(token)),
            (moments::REASON.into(), json!(reason)),
            (TENANT_ID.into(), json!(event.tenant_id?)),
        ]);
        if matches!(reason, Some(moments::LEFT_SPACE | moments::SPACE_DELETED)) {
            fields.insert(SPACE_ID.into(), json!(event.refs.space_id));
        }
        Some(Fields(fields))
    }

    fn render(&self, fields: &Fields, context: &RenderContext) -> Option<RenderedText> {
        fields.uuid(TOKEN_ID)?;
        let space = context.space_name(fields.optional_uuid(SPACE_ID)?);
        let org = context.org_name(Some(fields.uuid(TENANT_ID)?));
        let left = |name| message!(messages, "notifications-token-reason-left", name = name);
        let reason = match fields.text(moments::REASON) {
            Some(moments::LEFT_ORG) => Some(left(org)),
            Some(moments::LEFT_SPACE) => Some(left(space)),
            Some(moments::SPACE_DELETED) => Some(message!(
                messages,
                "notifications-token-reason-space-deleted",
                space = space,
            )),
            Some(moments::SERVER_RULE) => {
                Some(message!(messages, "notifications-token-reason-server-rule",))
            }
            _ => None,
        };
        let words = stopped(context.name_value(fields.uuid(TOKEN_ID)), reason);
        let action = Action {
            sentence: Some(message!(messages, "notifications-open-lorebay")),
            link: context.page_link(
                "/settings/tokens",
                message!(messages, "notifications-open-tokens"),
            ),
        };
        Some(RenderedText::sentence(words, Some(action)))
    }
}

fn stopped(token: Option<MessageValue>, reason: Option<Message>) -> Message {
    match (token, reason.map(MessageValue::Message)) {
        (Some(token), Some(reason)) => message!(
            messages,
            "notifications-token-stopped-because",
            token = token,
            reason = reason,
        ),
        (Some(token), None) => message!(messages, "notifications-token-stopped", token = token),
        (None, Some(reason)) => message!(
            messages,
            "notifications-token-stopped-unnamed-because",
            reason = reason,
        ),
        (None, None) => message!(messages, "notifications-token-stopped-unnamed"),
    }
}
