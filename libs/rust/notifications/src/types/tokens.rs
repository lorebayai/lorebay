use std::collections::BTreeMap;
use std::sync::Arc;

use lorebay_core::Event;
use serde_json::{Value, json};

use super::moments::{SPACE_ID, TENANT_ID};
use super::{
    Action, EmailRule, Fields, NotificationClass, NotificationType, RenderContext, RenderedText,
    TypeHandler, UpdateKind, moments,
};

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
        let space = context
            .name(fields.optional_uuid(SPACE_ID)?)
            .unwrap_or("a space you were in");
        let org = context
            .name(Some(fields.uuid(TENANT_ID)?))
            .unwrap_or("an org you were in");
        let reason = match fields.text(moments::REASON) {
            Some(moments::LEFT_ORG) => Some(format!("you left {org}")),
            Some(moments::LEFT_SPACE) => Some(format!("you left {space}")),
            Some(moments::SPACE_DELETED) => Some(format!("{space} was deleted")),
            Some(moments::SERVER_RULE) => Some("a server rule stopped it".to_owned()),
            _ => None,
        };
        let token = context
            .name(fields.uuid(TOKEN_ID))
            .map(|name| format!(" {name}"))
            .unwrap_or_default();
        let words = match reason {
            Some(reason) => format!("Your token{token} stopped: {reason}"),
            None => format!("Your token{token} stopped."),
        };
        let action = Action {
            sentence: "Open Lorebay.".into(),
            link: context.namespace_link(
                fields.uuid(TENANT_ID)?,
                "/settings/tokens",
                "Open Tokens",
            ),
        };
        Some(RenderedText::sentence(words, Some(action)))
    }
}
