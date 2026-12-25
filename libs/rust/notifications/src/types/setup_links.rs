use std::collections::BTreeMap;
use std::sync::Arc;

use lorebay_core::Event;
use lorebay_messages::{Value, message};
use lorebay_types::Surface;
use serde_json::json;
use url::Url;

use super::moments::TENANT_ID;
use super::{
    Action, AddressRead, EmailPace, EmailRule, Fields, Link, NotificationClass, NotificationType,
    RenderContext, RenderedText, TypeHandler,
};
use crate::messages;
use crate::zone::zoned_time;

pub const CONFIRM_LINK_TYPE_KEY: &str = "setup_links.confirm_link";

const EXPIRES_AT: &str = "expires_at";

/// The notice sent to the address named by a setup link.
pub struct ConfirmLinkNotice;

impl ConfirmLinkNotice {
    pub fn action(org: &str, url: Url) -> Action {
        let join = message!(
            messages,
            "notifications-confirm-link-join",
            org = Value::Text(org.into())
        );
        Action::builder()
            .sentence(Some(message!(
                messages,
                "notifications-confirm-link-sign-in"
            )))
            .link(Some(Link::builder().label(join).url(url).build()))
            .build()
    }
}

pub fn confirm_link_type(address: Arc<dyn AddressRead>) -> NotificationType {
    NotificationType::builder()
        .key(CONFIRM_LINK_TYPE_KEY)
        .class(NotificationClass::Activity { category: None })
        .email(EmailRule::Always {
            footer: message!(messages, "notifications-always-confirm-links"),
            listed: None,
            pace: EmailPace::AtOnce,
        })
        .moments(BTreeMap::from([(CONFIRM_LINK_TYPE_KEY.into(), vec![1])]))
        .surface(Some(Surface("sign_in")))
        .address(address)
        .handler(Arc::new(ConfirmLinkNotice))
        .build()
}

impl TypeHandler for ConfirmLinkNotice {
    fn fields(&self, event: &Event) -> Option<Fields> {
        Some(Fields(BTreeMap::from([
            (EXPIRES_AT.into(), event.metadata.get(EXPIRES_AT)?.clone()),
            (TENANT_ID.into(), json!(event.tenant_id?)),
        ])))
    }

    fn render(&self, fields: &Fields, context: &RenderContext) -> Option<RenderedText> {
        let org = context.name_value(fields.uuid(TENANT_ID))?;
        let until = zoned_time(fields.text(EXPIRES_AT)?.parse().ok()?, &context.zone);
        let subject = message!(
            messages,
            "notifications-confirm-link-subject",
            org = org.clone()
        );
        let asked = message!(messages, "notifications-confirm-link-asked", org = org);
        let once = message!(messages, "notifications-confirm-link-once", until = until);
        Some(
            RenderedText::builder()
                .subject(subject)
                .lines(vec![asked, once])
                .build(),
        )
    }
}
