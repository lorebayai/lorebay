use std::collections::BTreeMap;
use std::sync::Arc;

use lorebay_core::Event;
use lorebay_types::Surface;
use serde_json::json;
use url::Url;

use super::moments::TENANT_ID;
use super::{
    Action, AddressRead, EmailPace, EmailRule, Fields, Link, NotificationClass, NotificationType,
    RenderContext, RenderedText, TypeHandler,
};
use crate::zone::zoned_time;

pub const CONFIRM_LINK_TYPE_KEY: &str = "setup_links.confirm_link";

const EXPIRES_AT: &str = "expires_at";

/// The notice sent to the address named by a setup link.
pub struct ConfirmLinkNotice;

impl ConfirmLinkNotice {
    pub fn action(org: &str, url: Url) -> Action {
        Action::builder()
            .sentence("Sign in to Lorebay first.")
            .link(Some(
                Link::builder()
                    .label(format!("Join {org}"))
                    .url(url)
                    .build(),
            ))
            .build()
    }
}

pub fn confirm_link_type(address: Arc<dyn AddressRead>) -> NotificationType {
    NotificationType::builder()
        .key(CONFIRM_LINK_TYPE_KEY)
        .class(NotificationClass::Activity { category: None })
        .email(EmailRule::Always {
            phrase: "confirm links".into(),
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
        let org = context.name(fields.uuid(TENANT_ID))?;
        let until = zoned_time(fields.text(EXPIRES_AT)?.parse().ok()?, &context.zone);
        Some(RenderedText::builder()
            .subject(format!("Confirm joining {org} on Lorebay"))
            .lines(vec![
                format!("Someone signed in to Lorebay with another address asked to join {org} using this address."),
                format!("This link works once, until {until}, for the account that asked for it."),
            ])
            .build())
    }
}
