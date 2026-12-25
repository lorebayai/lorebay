use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use lorebay_core::Event;
use lorebay_messages::{Locale, Value};
use lorebay_types::Surface;
use serde_json::json;
use url::Url;

use super::{
    Action, AddressRead, EmailPace, EmailRule, Fields, Link, NotificationClass, NotificationType,
    RenderContext, RenderedText, TypeHandler,
};

pub const CONFIRM_LINK_TYPE_KEY: &str = "setup_links.confirm_link";

/// The notice sent to the address named by a setup link.
pub struct ConfirmLinkNotice {
    /// How long the link works.
    lifetime: Duration,
}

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

/// `lifetime` is `sign_in.advanced.links.confirm`, which the email states.
pub fn confirm_link_type(address: Arc<dyn AddressRead>, lifetime: Duration) -> NotificationType {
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
        .handler(Arc::new(ConfirmLinkNotice { lifetime }))
        .build()
}

impl TypeHandler for ConfirmLinkNotice {
    fn fields(&self, event: &Event) -> Option<Fields> {
        Some(Fields(BTreeMap::from([(
            "tenant_id".into(),
            json!(event.tenant_id?),
        )])))
    }

    fn render(&self, fields: &Fields, context: &RenderContext) -> Option<RenderedText> {
        let org = context.name(fields.uuid("tenant_id"))?;
        let lifetime = Value::Duration(self.lifetime).render(&Locale::ENGLISH)?;
        Some(RenderedText::builder()
            .subject(format!("Confirm joining {org} on Lorebay"))
            .lines(vec![
                format!("Someone signed in to Lorebay with another address asked to join {org} using this address."),
                format!("This link works once within {lifetime} for the account that asked for it."),
            ])
            .build())
    }
}
