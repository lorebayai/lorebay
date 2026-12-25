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
        let reason = match fields.text(moments::REASON) {
            Some(moments::LEFT_ORG) => Some(Stop::Left(org)),
            Some(moments::LEFT_SPACE) => Some(Stop::Left(space)),
            Some(moments::SPACE_DELETED) => Some(Stop::SpaceDeleted(space)),
            Some(moments::SERVER_RULE) => Some(Stop::ServerRule),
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

/// Why a token stopped, with the organization or space the reason names.
enum Stop {
    Left(MessageValue),
    ServerRule,
    SpaceDeleted(MessageValue),
}

fn stopped(token: Option<MessageValue>, reason: Option<Stop>) -> Message {
    match (token, reason) {
        (Some(token), Some(Stop::Left(name))) => message!(
            messages,
            "notifications-token-stopped-left",
            token = token,
            name = name,
        ),
        (Some(token), Some(Stop::SpaceDeleted(space))) => message!(
            messages,
            "notifications-token-stopped-space-deleted",
            token = token,
            space = space,
        ),
        (Some(token), Some(Stop::ServerRule)) => message!(
            messages,
            "notifications-token-stopped-server-rule",
            token = token,
        ),
        (Some(token), None) => message!(messages, "notifications-token-stopped", token = token),
        (None, Some(Stop::Left(name))) => message!(
            messages,
            "notifications-token-stopped-unnamed-left",
            name = name,
        ),
        (None, Some(Stop::SpaceDeleted(space))) => message!(
            messages,
            "notifications-token-stopped-unnamed-space-deleted",
            space = space,
        ),
        (None, Some(Stop::ServerRule)) => {
            message!(messages, "notifications-token-stopped-unnamed-server-rule")
        }
        (None, None) => message!(messages, "notifications-token-stopped-unnamed"),
    }
}
